//! Sets owner and permissions through the Windows API. Each item is opened once, without following
//! a link, and checked and changed through that handle.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_ALREADY_EXISTS, ERROR_DIR_NOT_EMPTY, ERROR_INVALID_FUNCTION,
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION, GENERIC_ALL,
    GENERIC_WRITE, HANDLE, HLOCAL, LocalFree, PSID,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetSecurityDescriptorOwner, GetTokenInformation, INHERIT_ONLY_ACE, IsWellKnownSid,
    LookupAccountSidW, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, SID_NAME_USE, SetKernelObjectSecurity, TOKEN_QUERY,
    TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, DELETE, FILE_ACCESS_RIGHTS, FILE_ALL_ACCESS,
    FILE_APPEND_DATA, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO,
    FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_SHARE_DELETE, FILE_SHARE_MODE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_WRITE_DATA, FileDispositionInfo, FileDispositionInfoEx,
    GetFileInformationByHandle, READ_CONTROL, SetFileInformationByHandle, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::{icacls, shown};
use crate::server::daemons::r#impl::install_artifacts::DAEMON_BUNDLE_FOLDER;

/// Owned by administrators, full access for them and SYSTEM, nothing inherited.
const FOLDER: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
const FILE: &str = "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)";

/// Starts the name of an item that takes another's place.
const NEW: &str = "scanopy-new-";

/// How much of another account's log is kept. A service start waits for the copy.
const LOG_KEPT: u64 = 16 * 1024 * 1024;

/// The server's settings, directly in the data folder.
const SETTINGS: &str = "server.env";

/// Where an item is.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// The data folder itself.
    Top,
    /// Directly in it, where a daemon run by hand writes its log as its own user.
    InTop,
    Deeper,
}

pub(super) fn limit(folder: &Path) -> Result<()> {
    let person = Person::current()?;
    if let Some(parent) = folder.parent() {
        remove_leftovers(parent);
    }
    // One that is there is checked below like any other.
    make(folder)?;
    let mut problems = Vec::new();
    if let Some(held) = limit_item(folder, true, Place::Top, &person)? {
        limit_contents(folder, &held, Place::InTop, &person, &mut problems);
    }
    let Some(first) = problems.first() else {
        return Ok(());
    };
    match problems.len() {
        1 => bail!("{first}"),
        count => {
            let listed = problems[..count.min(10)].join(" ");
            let more = count.saturating_sub(10);
            let rest = if more > 0 {
                format!(" {more} more aren't listed.")
            } else {
                String::new()
            };
            bail!("{count} problems. {listed}{rest}")
        }
    }
}

/// Whether the item is a plain file or folder that only administrators and SYSTEM have access to.
pub(super) fn is_limited(path: &Path) -> Result<bool> {
    let file = open(path, FILE_ACCESS_RIGHTS(0), FILE_SHARE_DELETE)?;
    let item = Item { path, file: &file };
    let is_folder = item.is_plain_folder(Place::Deeper)?;
    Descriptor::of(item.handle())?.is_limited(is_folder, false)
}

/// Whether it is `name`, directly in the data folder.
fn is_named(path: &Path, place: Place, name: &str) -> bool {
    place == Place::InTop
        && path
            .file_name()
            .is_some_and(|f| f.eq_ignore_ascii_case(name))
}

/// What to do about an item that isn't limited to administrators: `fix` it if an administrator made
/// it so (`cause`), and delete it otherwise, since another account may have planted it.
fn way_out(path: &Path, place: Place, cause: &str, fix: Option<String>) -> String {
    let delete = match place {
        Place::Top => "stop the Scanopy services, delete the folder and try again.",
        Place::InTop | Place::Deeper => "delete it and try again.",
    };
    if is_named(path, place, DAEMON_BUNDLE_FOLDER) {
        return format!("To go on, {delete} The daemon bundle then has to be downloaded again.");
    }
    let fix = match fix {
        Some(fix) => format!(
            "If an administrator {cause}, run {fix} in PowerShell and try again. If not, {delete}"
        ),
        None => format!("To go on, {delete}"),
    };
    if place == Place::Top || is_named(path, place, SETTINGS) {
        return format!(
            "{fix} A server's settings, its license key and the only record of its database go with it, so an uninstall afterwards leaves PostgreSQL in place."
        );
    }
    fix
}

/// What to do about a link. No command, since one could follow it.
fn without_link(path: &Path, place: Place) -> &'static str {
    if is_named(path, place, SETTINGS) {
        "An administrator has to replace it with a file of its own. Delete it unless an administrator put it there."
    } else {
        "Remove it, then try again."
    }
}

/// For an item whose permissions shut administrators out. No command, since it may be a link.
fn shut_out(path: &Path, error: &std::io::Error) -> anyhow::Error {
    anyhow::anyhow!(
        "Can't open {}: {error} An administrator has to replace it or its permissions. Delete it unless an administrator put it there.",
        name(path)
    )
}

/// Makes the folder with its permissions already set. Returns `false` when something is there.
fn make(folder: &Path) -> Result<bool> {
    let wanted = Descriptor::parse(FOLDER)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: wanted.0.0,
        bInheritHandle: BOOL(0),
    };
    // SAFETY: `wanted` outlives the call that reads it through `attributes`.
    match unsafe { CreateDirectoryW(&HSTRING::from(folder), Some(&attributes)) } {
        Ok(()) => Ok(true),
        Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => Ok(false),
        Err(e) => Err(e).with_context(|| format!("Can't make {}", name(folder))),
    }
}

/// The path for a message, in quotes and with a long middle left out, so a name can't pass for a
/// sentence of the message.
fn name(path: &Path) -> String {
    let path: Vec<char> = shown(&path.to_string_lossy()).chars().collect();
    let text = |part: &[char]| part.iter().collect::<String>();
    if path.len() <= 160 {
        return format!("\"{}\"", text(&path));
    }
    format!(
        "\"{}...{}\"",
        text(&path[..80]),
        text(&path[path.len() - 60..])
    )
}

/// Opens the item itself, not what it links to, for its permissions and for `access`. Others can
/// read and write it meanwhile, and rename or delete it with `FILE_SHARE_DELETE` in `share`.
fn open(path: &Path, access: FILE_ACCESS_RIGHTS, share: FILE_SHARE_MODE) -> std::io::Result<File> {
    let permissions = READ_CONTROL | WRITE_DAC | WRITE_OWNER | FILE_READ_ATTRIBUTES;
    OpenOptions::new()
        .access_mode((permissions | access).0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | share).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
}

/// Opens a folder so that nobody can rename or replace it. Windows applies sharing only to a
/// handle that also asks to read, write or delete.
fn hold(path: &Path) -> std::io::Result<File> {
    open(path, FILE_LIST_DIRECTORY, FILE_SHARE_MODE(0))
}

/// A folder that nobody can rename or replace while this is held.
struct Held {
    _file: File,
    /// Made by this run.
    is_new: bool,
}

/// Limits what the folder holds. Goes on after a problem, so one item leaves no other open.
fn limit_contents(
    folder: &Path,
    held: &Held,
    place: Place,
    person: &Person,
    problems: &mut Vec<String>,
) {
    remove_leftovers(folder);
    // Listed first, since replacing an item adds another.
    let entries = std::fs::read_dir(folder).and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
    let mut entries = match entries {
        Ok(entries) => entries,
        Err(e) => return problems.push(format!("Can't read {}: {e}", name(folder))),
    };
    // Logs last, since one may have to be copied.
    entries.sort_by_key(|entry| is_log(&entry.path()));
    for entry in entries {
        let path = entry.path();
        let is_folder = entry.file_type().is_ok_and(|t| t.is_dir());
        match limit_item(&path, is_folder, place, person) {
            Ok(Some(held)) => limit_contents(&path, &held, Place::Deeper, person, problems),
            Ok(None) => {}
            Err(e) => problems.push(format!("{e:#}")),
        }
    }
    // The next try puts a new one in its place.
    if !held.is_new && is_empty(folder) {
        problems.push(format!(
            "{} was emptied while it was checked. Try again.",
            name(folder)
        ));
    }
}

fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

/// Removes what a run that was interrupted left. A younger one may be in use by another service.
fn remove_leftovers(folder: &Path) {
    let old = |entry: &std::fs::DirEntry| {
        let modified = entry.metadata().and_then(|m| m.modified());
        modified.is_ok_and(|m| m.elapsed().is_ok_and(|age| age.as_secs() > 3600))
    };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(NEW) && old(&entry) {
            // Never what a folder holds.
            let _ =
                std::fs::remove_dir(entry.path()).or_else(|_| std::fs::remove_file(entry.path()));
        }
    }
}

fn is_log(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("log"))
}

/// Limits one item. Returns a folder, held in place while its contents are limited.
fn limit_item(path: &Path, is_folder: bool, place: Place, person: &Person) -> Result<Option<Held>> {
    let is_new = is_folder && replace_empty_folder(path, place, person)?;
    let opened = if is_folder {
        hold(path)
    } else {
        open(path, FILE_ACCESS_RIGHTS(0), FILE_SHARE_DELETE)
    };
    let file = match opened {
        Ok(file) => file,
        // A running daemon replaced it.
        Err(e) if e.kind() == ErrorKind::NotFound && place != Place::Top => return Ok(None),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            let shut_out = shut_out(path, &e);
            if is_folder {
                bail!("{shut_out} If another program has it open, restart Windows and try again.");
            }
            return Err(shut_out);
        }
        Err(e) => return Err(e).with_context(|| format!("Can't open {}", name(path))),
    };
    let item = Item { path, file: &file };
    match item.check(place, person)? {
        Checked::Folder => {
            item.set(true, place)?;
            Ok(Some(Held {
                _file: file,
                is_new,
            }))
        }
        Checked::File => {
            item.set(false, place)?;
            Ok(None)
        }
        Checked::OthersLog => {
            drop(file);
            replace_log(path, person)?;
            Ok(None)
        }
    }
}

/// Puts a new folder in the place of an empty one, and returns whether it did. Leaves a folder that
/// holds something.
fn replace_empty_folder(path: &Path, place: Place, person: &Person) -> Result<bool> {
    if !is_empty(path) {
        return Ok(false);
    }
    let replacing = || format!("Can't replace the empty folder {}", name(path));
    let file = match open(path, DELETE, FILE_SHARE_DELETE) {
        Ok(file) => file,
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) => bail!(
            "Another program has the empty folder {} open. Restart Windows, then try again.",
            name(path)
        ),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(shut_out(path, &e)),
        Err(e) => return Err(e).with_context(replacing),
    };
    let item = Item { path, file: &file };
    item.check(place, person)?;
    // Made first, so the folder around it is at no time empty itself.
    let fresh = beside(path);
    if !make(&fresh)? {
        bail!("{} is already there.", name(&fresh));
    }
    let result = match item.delete() {
        // Something was put in it since. The next steps check that.
        Err(e) if e.code() == ERROR_DIR_NOT_EMPTY.to_hresult() => std::fs::remove_dir(&fresh)
            .with_context(replacing)
            .map(|()| false),
        Err(e) => Err(e).with_context(replacing),
        Ok(()) => {
            drop(file);
            std::fs::rename(&fresh, path)
                .with_context(|| {
                    format!(
                        "{}. If another program has it open, restart Windows and try again",
                        replacing()
                    )
                })
                .map(|()| true)
        }
    };
    if result.is_err() {
        let _ = std::fs::remove_dir(&fresh);
    }
    result
}

/// Copies a log another account owns into a new file, which that account has no handle to. One over
/// [`LOG_KEPT`] starts empty.
fn replace_log(path: &Path, person: &Person) -> Result<()> {
    let replacing = || format!("Can't replace the log {}", name(path));
    let mut file =
        open(path, FILE_READ_DATA | DELETE, FILE_SHARE_DELETE).with_context(replacing)?;
    // Refuses a link that took its place.
    Item { path, file: &file }.check(Place::InTop, person)?;
    let fresh = beside(path);
    let result = File::create_new(&fresh)
        .and_then(|new| Ok((new, open(&fresh, FILE_ACCESS_RIGHTS(0), FILE_SHARE_DELETE)?)))
        .with_context(replacing)
        .and_then(|(mut new, limited)| {
            // The account running this owns a new file on some machines.
            Item {
                path: &fresh,
                file: &limited,
            }
            .set(false, Place::InTop)?;
            copy_log(&mut file, &mut new).with_context(replacing)
        })
        .and_then(|()| Item { path, file: &file }.delete().with_context(replacing));
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh);
        return result;
    }
    drop(file);
    std::fs::rename(&fresh, path).with_context(|| {
        // The original is gone, so the copy gets a name that is never cleaned up.
        let kept = path.with_extension(format!("{}.log", uuid::Uuid::new_v4()));
        let kept = if std::fs::rename(&fresh, &kept).is_ok() {
            kept
        } else {
            fresh.clone()
        };
        format!("{}. Its content is in {}", replacing(), name(&kept))
    })
}

fn copy_log(file: &mut File, new: &mut File) -> std::io::Result<()> {
    if file.metadata()?.len() > LOG_KEPT {
        return writeln!(
            new,
            "This log starts here. The earlier one belonged to another account and was too large to copy."
        );
    }
    std::io::copy(&mut file.take(LOG_KEPT), new).map(|_| ())
}

/// An unused name in the same folder.
fn beside(path: &Path) -> PathBuf {
    path.with_file_name(format!("{NEW}{}", uuid::Uuid::new_v4()))
}

enum Checked {
    File,
    Folder,
    /// A log directly in the data folder that another account owns.
    OthersLog,
}

struct Item<'a> {
    path: &'a Path,
    file: &'a File,
}

impl Item<'_> {
    fn handle(&self) -> HANDLE {
        HANDLE(self.file.as_raw_handle() as isize)
    }

    /// Stops on a link, and on an item another account owns or can change.
    fn check(&self, place: Place, person: &Person) -> Result<Checked> {
        let path = name(self.path);
        let is_folder = self.is_plain_folder(place)?;
        let found = Descriptor::of(self.handle())
            .with_context(|| format!("Can't read the permissions of {path}"))?;
        let owner = found.owner()?;
        let owned = is_administrator(owner) || person.is(owner);
        let changeable = !is_folder && found.others_can_change(person)?;
        let is_log = !is_folder && place == Place::InTop && is_log(self.path);
        if is_log {
            // A running service writes to its own log, so that one is limited in place.
            return Ok(if owned {
                Checked::File
            } else {
                Checked::OthersLog
            });
        }
        if !owned {
            // Only the item itself: what a folder holds may be another account's.
            let fix = icacls(&self.path.to_string_lossy(), "/setowner '*S-1-5-32-544'");
            bail!(
                "{path} belongs to {}, not to the Administrators group. {}",
                account_name(owner),
                way_out(self.path, place, "put it there", fix)
            );
        }
        if changeable {
            let fix = icacls(&self.path.to_string_lossy(), "/reset");
            bail!(
                "Another account can change {path}. {}",
                way_out(
                    self.path,
                    place,
                    "gave that access and you trust what the file holds",
                    fix
                )
            );
        }
        Ok(if is_folder {
            Checked::Folder
        } else {
            Checked::File
        })
    }

    /// Sets owner and permissions in one call, unless they are right already.
    fn set(&self, is_folder: bool, place: Place) -> Result<()> {
        let path = name(self.path);
        if Descriptor::of(self.handle())?.is_limited(is_folder, place == Place::Top)? {
            return Ok(());
        }
        let wanted = Descriptor::parse(if is_folder { FOLDER } else { FILE })?;
        let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        // SAFETY: the handle is open and `wanted` is a valid descriptor.
        unsafe { SetKernelObjectSecurity(self.handle(), parts, wanted.0) }
            .with_context(|| format!("Can't limit {path} to administrators"))?;
        self.is_plain_folder(place)?;
        if !Descriptor::of(self.handle())?.is_limited(is_folder, true)? {
            bail!("Limiting {path} to administrators had no effect.");
        }
        Ok(())
    }

    /// Deletes the item through its handle. Its name is free once this handle is
    /// closed, whoever else has it open. Windows refuses for a folder that holds something.
    fn delete(&self) -> windows::core::Result<()> {
        let posix = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
                FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0,
            ),
        };
        let unsupported = [
            ERROR_INVALID_PARAMETER,
            ERROR_INVALID_FUNCTION,
            ERROR_NOT_SUPPORTED,
        ];
        match self.set_info(FileDispositionInfoEx, &posix) {
            // Then the name is free once the last handle is closed. The caller's rename fails
            // until it is.
            Err(e) if unsupported.iter().any(|u| e.code() == u.to_hresult()) => {
                let ordinary = FILE_DISPOSITION_INFO {
                    DeleteFile: true.into(),
                };
                self.set_info(FileDispositionInfo, &ordinary)
            }
            result => result,
        }
    }

    /// `info` is the struct that `class` names.
    fn set_info<T>(&self, class: FILE_INFO_BY_HANDLE_CLASS, info: &T) -> windows::core::Result<()> {
        // SAFETY: the pointer and the size are those of `info`.
        unsafe {
            SetFileInformationByHandle(
                self.handle(),
                class,
                std::ptr::from_ref(info).cast(),
                size_of::<T>() as u32,
            )
        }
    }

    /// Whether the item is a folder. Stops on a link, and on a file with a second name.
    fn is_plain_folder(&self, place: Place) -> Result<bool> {
        let path = name(self.path);
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open and `info` is writable.
        unsafe { GetFileInformationByHandle(self.handle(), &mut info) }
            .with_context(|| format!("Can't read {path}"))?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            if place == Place::Top {
                bail!(
                    "{path} is a link. Scanopy needs a folder there. Stop the Scanopy services, remove the link, move the folder it points to into its place, then try again."
                );
            }
            bail!("{path} is a link. {}", without_link(self.path, place));
        }
        let is_folder = info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        if !is_folder && info.nNumberOfLinks > 1 {
            bail!(
                "{path} is a hard link to another file. {}",
                without_link(self.path, place)
            );
        }
        Ok(is_folder)
    }
}

/// A security descriptor Windows allocated, or one read into a buffer.
struct Descriptor(PSECURITY_DESCRIPTOR, Option<Vec<u64>>);

impl Drop for Descriptor {
    fn drop(&mut self) {
        if self.1.is_none() {
            // SAFETY: `parse` got it from an allocation the caller frees with LocalFree.
            let _ = unsafe { LocalFree(HLOCAL(self.0.0)) };
        }
    }
}

/// One entry of a permission list. `sid` points into the descriptor it came from.
struct Entry {
    ace_type: u8,
    flags: u8,
    rights: u32,
    sid: PSID,
}

impl Descriptor {
    fn parse(text: &str) -> Result<Self> {
        let mut parsed = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `parsed` is writable, and `Drop` frees what the call allocates.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(text),
                SDDL_REVISION_1,
                &mut parsed,
                None,
            )
        }?;
        Ok(Self(parsed, None))
    }

    fn of(handle: HANDLE) -> Result<Self> {
        let parts = (OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION).0;
        let mut needed = 0;
        let none = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the first call only asks for the size, and the second gets that many bytes.
        let _ = unsafe { GetKernelObjectSecurity(handle, parts, none, 0, &mut needed) };
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8).max(1)];
        let read = PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast());
        let size = (buffer.len() * 8) as u32;
        unsafe { GetKernelObjectSecurity(handle, parts, read, size, &mut needed) }?;
        Ok(Self(read, Some(buffer)))
    }

    fn owner(&self) -> Result<PSID> {
        let (mut owner, mut defaulted) = (PSID::default(), BOOL(0));
        // SAFETY: the descriptor is valid, and the owner points into it.
        unsafe { GetSecurityDescriptorOwner(self.0, &mut owner, &mut defaulted) }?;
        if owner.0.is_null() {
            bail!("It has no owner.");
        }
        Ok(owner)
    }

    /// The permission list. `None` when there is none, which gives everyone full access.
    fn entries(&self) -> Result<Option<Vec<Entry>>> {
        let (mut present, mut defaulted) = (BOOL(0), BOOL(0));
        let mut list: *mut ACL = std::ptr::null_mut();
        // SAFETY: the descriptor is valid, and the list points into it.
        unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut list, &mut defaulted) }?;
        if !present.as_bool() || list.is_null() {
            return Ok(None);
        }
        let mut entries = Vec::new();
        // SAFETY: `list` is a valid list. Every entry has a header. The mask and account are read
        // only from the types that have them where ACCESS_ALLOWED_ACE does.
        for index in 0..u32::from(unsafe { (*list).AceCount }) {
            let mut entry: *mut c_void = std::ptr::null_mut();
            unsafe { GetAce(list, index, &mut entry) }?;
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            let header = unsafe { (*entry).Header };
            let (rights, sid) = if matches!(header.AceType, ALLOWED | DENIED) {
                let sid = unsafe { std::ptr::addr_of_mut!((*entry).SidStart) };
                (unsafe { (*entry).Mask }, PSID(sid.cast()))
            } else {
                (0, PSID::default())
            };
            entries.push(Entry {
                ace_type: header.AceType,
                flags: header.AceFlags,
                rights,
                sid,
            });
        }
        Ok(Some(entries))
    }

    /// Whether an account other than administrators, SYSTEM and `person` can write or delete the
    /// file, or change its permissions.
    fn others_can_change(&self, person: &Person) -> Result<bool> {
        let change = (FILE_WRITE_DATA | FILE_APPEND_DATA | DELETE | WRITE_DAC | WRITE_OWNER).0
            | GENERIC_WRITE.0
            | GENERIC_ALL.0;
        let Some(entries) = self.entries()? else {
            return Ok(true);
        };
        Ok(entries.iter().any(|entry| {
            let applies = entry.flags & INHERIT_ONLY_ACE.0 as u8 == 0;
            match entry.ace_type {
                DENIED => false,
                ALLOWED => {
                    applies
                        && entry.rights & change != 0
                        && !is_administrator(entry.sid)
                        && !person.is(entry.sid)
                }
                // Scanopy sets no other type, so nothing here vouches for it.
                _ => applies,
            }
        }))
    }

    /// Whether administrators own it, and they and SYSTEM have full access and nobody else any.
    /// With `protected`, it also inherits nothing.
    fn is_limited(&self, is_folder: bool, protected: bool) -> Result<bool> {
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: the descriptor is valid.
        unsafe { GetSecurityDescriptorControl(self.0, &mut control, &mut revision) }?;
        if !is_administrator(self.owner()?) || (protected && control & SE_DACL_PROTECTED.0 == 0) {
            return Ok(false);
        }
        let Some(entries) = self.entries()? else {
            return Ok(false);
        };
        let inherit = (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE).0 as u8;
        let (mut administrators, mut system) = (false, false);
        for entry in entries {
            if entry.ace_type != ALLOWED || !is_administrator(entry.sid) {
                return Ok(false);
            }
            let full = entry.rights == FILE_ALL_ACCESS.0
                && entry.flags & INHERIT_ONLY_ACE.0 as u8 == 0
                && (!is_folder || entry.flags & inherit == inherit);
            // SAFETY: `sid` points into this descriptor.
            if unsafe { IsWellKnownSid(entry.sid, WinLocalSystemSid) }.as_bool() {
                system |= full;
            } else {
                administrators |= full;
            }
        }
        Ok(administrators && system)
    }
}

/// `ACCESS_ALLOWED_ACE_TYPE` and `ACCESS_DENIED_ACE_TYPE`.
const ALLOWED: u8 = 0;
const DENIED: u8 = 1;

/// Whether it is the Administrators group or SYSTEM.
fn is_administrator(sid: PSID) -> bool {
    // SAFETY: `sid` points into a descriptor that is still alive.
    unsafe {
        IsWellKnownSid(sid, WinBuiltinAdministratorsSid).as_bool()
            || IsWellKnownSid(sid, WinLocalSystemSid).as_bool()
    }
}

/// The account running this process.
struct Person(Vec<u64>);

impl Person {
    fn current() -> Result<Self> {
        let mut token = HANDLE::default();
        let mut needed = 0;
        // SAFETY: the token is closed below, and the buffer has the size the first call names.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
            let mut buffer = vec![0u64; (needed as usize).div_ceil(8).max(1)];
            let read = GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                (buffer.len() * 8) as u32,
                &mut needed,
            );
            let _ = CloseHandle(token);
            read?;
            Ok(Self(buffer))
        }
    }

    fn is(&self, sid: PSID) -> bool {
        // SAFETY: the buffer holds the TOKEN_USER the constructor read.
        unsafe { EqualSid((*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid, sid) }.is_ok()
    }
}

fn account_name(sid: PSID) -> String {
    let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
    let (mut name_len, mut domain_len) = (256, 256);
    let mut use_ = SID_NAME_USE::default();
    // SAFETY: both buffers have the lengths passed with them.
    let found = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            PWSTR(name.as_mut_ptr()),
            &mut name_len,
            PWSTR(domain.as_mut_ptr()),
            &mut domain_len,
            &mut use_,
        )
    };
    if found.is_err() {
        return "an account Windows can't name".into();
    }
    let text = |part: &[u16], len: u32| shown(&String::from_utf16_lossy(&part[..len as usize]));
    format!("{}\\{}", text(&domain, domain_len), text(&name, name_len))
}

/// These need an administrator, as a CI runner is.
#[cfg(test)]
mod tests {
    use super::super::{is_log_limited, limit_for_uninstall};
    use super::*;

    /// Everyone may read.
    const OPEN: &str = "O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FR;;;WD)";

    fn set(path: &Path, permissions: &str) {
        let file = open(path, FILE_ACCESS_RIGHTS(0), FILE_SHARE_DELETE).unwrap();
        let item = Item { path, file: &file };
        let wanted = Descriptor::parse(permissions).unwrap();
        let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        unsafe { SetKernelObjectSecurity(item.handle(), parts, wanted.0) }.unwrap();
    }

    fn is_limited(path: &Path) -> bool {
        super::is_limited(path).unwrap()
    }

    fn run(command: &str) {
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", command])
            .output()
            .unwrap();
        assert!(output.status.success(), "{command}: {output:?}");
    }

    /// The Guests group stands for another account.
    fn give_away(path: &Path) {
        let given = std::process::Command::new("icacls")
            .arg(path)
            .args(["/setowner", "*S-1-5-32-546"])
            .output()
            .unwrap();
        assert!(given.status.success());
    }

    /// An open folder with a file in it.
    fn data_folder() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Scanopy");
        std::fs::create_dir(&folder).unwrap();
        set(&folder, OPEN);
        let config = folder.join("config.json");
        std::fs::write(&config, "{}").unwrap();
        (dir, folder, config)
    }

    #[test]
    fn a_problem_leaves_nothing_else_open() {
        let (dir, folder, config) = data_folder();
        std::fs::write(dir.path().join("other"), "").unwrap();
        std::fs::hard_link(dir.path().join("other"), folder.join("a-link")).unwrap();
        let written = folder.join("b-written");
        std::fs::write(&written, "").unwrap();
        set(&written, "O:BAD:P(A;;FA;;;BA)(A;;FW;;;WD)");
        assert!(!is_limited(&config));

        let error = limit(&folder).unwrap_err().to_string();
        assert!(
            error.contains("a-link") && error.contains("b-written"),
            "{error}"
        );
        assert!(is_limited(&folder) && is_limited(&config));

        std::fs::remove_file(folder.join("a-link")).unwrap();
        std::fs::remove_file(&written).unwrap();
        limit(&folder).unwrap();
    }

    #[test]
    fn an_empty_folder_is_made_new() {
        let (_dir, folder, _) = data_folder();
        let (kept, empty) = (folder.join("kept"), folder.join("empty"));
        std::fs::create_dir(&kept).unwrap();
        std::fs::write(kept.join("file"), "").unwrap();
        std::fs::create_dir(&empty).unwrap();
        limit(&folder).unwrap();

        // Limited already, and still replaced.
        let before = (id(&kept), id(&empty));
        limit(&folder).unwrap();
        assert_eq!(id(&kept), before.0);
        assert_ne!(id(&empty), before.1);
        assert!(is_limited(&empty));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
    }

    #[test]
    fn what_an_interrupted_run_left_is_removed() {
        let (_dir, folder, _) = data_folder();
        let (old, young) = (beside(&folder.join("a")), beside(&folder.join("a")));
        std::fs::write(&young, "").unwrap();
        let hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        File::create(&old).unwrap().set_modified(hours_ago).unwrap();
        limit(&folder).unwrap();
        assert!(young.exists() && !old.exists());
    }

    /// Tells a folder or file from another that has its name.
    fn id(path: &Path) -> (u32, u32) {
        let file = open(path, FILE_ACCESS_RIGHTS(0), FILE_SHARE_DELETE).unwrap();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let handle = HANDLE(file.as_raw_handle() as isize);
        unsafe { GetFileInformationByHandle(handle, &mut info) }.unwrap();
        (info.nFileIndexHigh, info.nFileIndexLow)
    }

    #[test]
    fn a_folder_emptied_by_the_check_is_made_new() {
        let old = |folder: &Path| {
            let hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
            let left = File::create(beside(&folder.join("a"))).unwrap();
            left.set_modified(hours_ago).unwrap();
        };
        let (_dir, folder, config) = data_folder();
        let below = folder.join("below");
        std::fs::create_dir(&below).unwrap();
        old(&below);
        let before = id(&below);
        assert!(limit(&folder).is_err());
        limit(&folder).unwrap();
        assert_ne!(id(&below), before);

        std::fs::remove_file(config).unwrap();
        std::fs::remove_dir(&below).unwrap();
        old(&folder);
        let before = id(&folder);
        assert!(limit(&folder).is_err());
        limit(&folder).unwrap();
        assert_ne!(id(&folder), before);
        assert!(is_limited(&folder));
    }

    #[test]
    fn a_log_is_copied_only_when_another_account_owns_it() {
        let (_dir, folder, _) = data_folder();
        let log = folder.join("daemon.log");
        for (owner, size, is_same, len) in [
            ("BA", 3, true, 3),
            ("BG", 3, false, 3),
            ("BG", LOG_KEPT + 1, false, 0),
        ] {
            let _ = std::fs::remove_file(&log);
            File::create(&log).unwrap().set_len(size).unwrap();
            set(&log, "O:BAD:P(A;;FA;;;BA)(A;;FA;;;WD)");
            if owner == "BG" {
                give_away(&log);
            }
            let before = id(&log);
            limit(&folder).unwrap();
            assert!(is_limited(&log));
            assert_eq!(id(&log) == before, is_same);
            if len > 0 {
                assert_eq!(std::fs::metadata(&log).unwrap().len(), len);
            } else {
                assert!(std::fs::metadata(&log).unwrap().len() < 1024);
            }
        }
    }

    #[test]
    fn an_uninstall_stops_at_a_junction_and_leaves_a_missing_folder_missing() {
        let (dir, folder, _) = data_folder();
        let missing = dir.path().join("missing");
        limit_for_uninstall(&missing).unwrap();
        assert!(!missing.exists());

        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("config.json"), "{}").unwrap();
        let link = folder.join("daemon");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &elsewhere])
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(limit_for_uninstall(&folder).is_err());
        std::fs::remove_dir(&link).unwrap();
        limit_for_uninstall(&folder).unwrap();
    }

    /// Another account may have planted the item, so no command comes without that condition.
    #[test]
    fn a_command_is_only_for_what_an_administrator_made() {
        let (dir, folder, config) = data_folder();
        let settings = folder.join(SETTINGS);
        std::fs::write(&settings, "A=b").unwrap();
        let below = folder.join("below");
        std::fs::create_dir(&below).unwrap();
        std::fs::write(below.join("file"), "").unwrap();
        let bundle = folder.join(DAEMON_BUNDLE_FOLDER);
        std::fs::create_dir(&bundle).unwrap();
        std::fs::write(bundle.join("version"), "").unwrap();
        let stopped = || limit(&folder).unwrap_err().to_string();

        give_away(&bundle);
        let error = stopped();
        assert!(
            error.contains("delete it") && !error.contains("icacls"),
            "{error}"
        );
        std::fs::remove_dir_all(&bundle).unwrap();

        std::fs::hard_link(&settings, dir.path().join("second")).unwrap();
        let error = stopped();
        assert!(
            error.contains("hard link") && !error.contains("icacls") && !error.contains("Remove"),
            "{error}"
        );
        std::fs::remove_file(dir.path().join("second")).unwrap();

        for (path, loses_settings) in [
            (&config, false),
            (&below, false),
            (&settings, true),
            (&folder, true),
        ] {
            give_away(path);
            let error = stopped();
            assert!(
                error.contains("If an administrator put it there, run icacls")
                    && error.contains("If not,")
                    && !error.contains("/T"),
                "{error}"
            );
            assert_eq!(error.contains("license key"), loses_settings, "{error}");
            let fix = icacls(&path.to_string_lossy(), "/setowner '*S-1-5-32-544'").unwrap();
            run(&fix);
            limit(&folder).unwrap();
        }
    }

    #[test]
    fn a_log_is_used_only_where_no_other_account_can_reach_it() {
        let (dir, folder, config) = data_folder();
        let log = folder.join("daemon.log");
        limit(&folder).unwrap();
        assert!(is_log_limited(&log, &folder));
        std::fs::write(&log, "").unwrap();
        limit(&folder).unwrap();

        // Another file's problem leaves the log usable.
        set(&config, "O:BAD:P(A;;FA;;;BA)(A;;FW;;;WD)");
        assert!(limit(&folder).is_err());
        assert!(is_log_limited(&log, &folder));

        std::fs::hard_link(&log, dir.path().join("second")).unwrap();
        assert!(!is_log_limited(&log, &folder));
        std::fs::remove_file(dir.path().join("second")).unwrap();
        assert!(is_log_limited(&log, &folder));

        set(&folder, OPEN);
        assert!(!is_log_limited(&log, &folder));
    }

    #[test]
    fn a_reset_file_passes() {
        let (_dir, folder, config) = data_folder();
        set(&config, "O:BAD:P(A;;FA;;;BA)(A;;FA;;;WD)");
        let error = limit(&folder).unwrap_err().to_string();
        assert!(error.contains("/reset"), "{error}");
        let command = icacls(&config.to_string_lossy(), "/reset").unwrap();
        run(&command);
        limit(&folder).unwrap();
        assert!(is_limited(&config));
    }

    #[test]
    fn a_held_folder_stays_in_place() {
        let (dir, folder, _) = data_folder();
        let held = hold(&folder).unwrap();
        assert!(std::fs::rename(&folder, dir.path().join("moved")).is_err());
        drop(held);
        std::fs::rename(&folder, dir.path().join("moved")).unwrap();
    }
}

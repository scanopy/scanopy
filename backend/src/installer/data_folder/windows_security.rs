//! Safe functions over the Windows calls that read and set owners and permissions. Every call works
//! on an open file, so the item can't be swapped between two of them. The rules about who may own or
//! change what are in [`super::windows_acl`].

use std::ffi::c_void;
use std::fs::File;
use std::marker::PhantomData;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use anyhow::{Result, bail};
use windows::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    HANDLE, HLOCAL, LocalFree, PSID,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_FLAGS, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetSecurityDescriptorOwner, GetTokenInformation, IsWellKnownSid, LookupAccountSidW,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES,
    SID_NAME_USE, SetKernelObjectSecurity, TOKEN_QUERY, TOKEN_USER, TokenUser, WELL_KNOWN_SID_TYPE,
    WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
    FILE_DISPOSITION_INFO_EX_FLAGS, FILE_INFO_BY_HANDLE_CLASS, FileDispositionInfo,
    FileDispositionInfoEx, GetFileInformationByHandle, SetFileInformationByHandle,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::shown;

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle() as isize)
}

/// A zeroed buffer of at least `bytes` bytes, aligned for the structs Windows writes into it.
fn aligned_buffer(bytes: u32) -> Vec<u64> {
    vec![0; (bytes as usize).div_ceil(size_of::<u64>()).max(1)]
}

fn size_in_bytes(buffer: &[u64]) -> u32 {
    size_of_val(buffer) as u32
}

/// Makes a folder that has `wanted` from the start.
pub(super) fn create_folder(folder: &Path, wanted: &Descriptor) -> windows::core::Result<()> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: wanted.raw.0,
        bInheritHandle: BOOL(0),
    };
    // SAFETY: `wanted` outlives the call that reads it through `attributes`.
    unsafe { CreateDirectoryW(&HSTRING::from(folder), Some(&attributes)) }
}

/// Sets owner and permissions in one call.
pub(super) fn set_security(file: &File, wanted: &Descriptor) -> windows::core::Result<()> {
    let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: the handle is open and `wanted` is a valid descriptor.
    unsafe { SetKernelObjectSecurity(handle(file), parts, wanted.raw) }
}

pub(super) fn information(file: &File) -> windows::core::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and `info` is writable.
    unsafe { GetFileInformationByHandle(handle(file), &mut info) }?;
    Ok(info)
}

/// Deletes the item through its handle. Its name is free once this handle is closed, whoever else
/// has it open. Windows refuses for a folder that holds something.
pub(super) fn delete(file: &File) -> windows::core::Result<()> {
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
    match set_information(file, FileDispositionInfoEx, &posix) {
        // Then the name is free once the last handle is closed. The caller's rename fails until it
        // is.
        Err(e) if unsupported.iter().any(|u| e.code() == u.to_hresult()) => {
            let ordinary = FILE_DISPOSITION_INFO {
                DeleteFile: true.into(),
            };
            set_information(file, FileDispositionInfo, &ordinary)
        }
        result => result,
    }
}

/// `info` is the struct that `class` names.
fn set_information<T>(
    file: &File,
    class: FILE_INFO_BY_HANDLE_CLASS,
    info: &T,
) -> windows::core::Result<()> {
    // SAFETY: the pointer and the size are those of `info`.
    unsafe {
        SetFileInformationByHandle(
            handle(file),
            class,
            std::ptr::from_ref(info).cast(),
            size_of::<T>() as u32,
        )
    }
}

/// A valid security descriptor: an item's owner and who has access to it.
pub(super) struct Descriptor {
    raw: PSECURITY_DESCRIPTOR,
    /// The memory `raw` points to. `None` when Windows allocated it.
    buffer: Option<Vec<u64>>,
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        if self.buffer.is_none() {
            // SAFETY: `parse` got it from an allocation the caller frees with LocalFree.
            let _ = unsafe { LocalFree(HLOCAL(self.raw.0)) };
        }
    }
}

/// One entry of a permission list.
pub(super) struct Entry<'a> {
    pub(super) flags: ACE_FLAGS,
    pub(super) access: Access<'a>,
}

pub(super) enum Access<'a> {
    Allowed {
        rights: u32,
        account: Account<'a>,
    },
    Denied,
    /// A type Scanopy never sets.
    Other,
}

/// `ACCESS_ALLOWED_ACE_TYPE` and `ACCESS_DENIED_ACE_TYPE`.
const ALLOWED: u8 = 0;
const DENIED: u8 = 1;

impl Descriptor {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let mut raw = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `raw` is writable, and `Drop` frees what the call allocates.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(text),
                SDDL_REVISION_1,
                &mut raw,
                None,
            )
        }?;
        Ok(Self { raw, buffer: None })
    }

    pub(super) fn of(file: &File) -> Result<Self> {
        let parts = (OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION).0;
        let mut needed = 0;
        let none = PSECURITY_DESCRIPTOR::default();
        // SAFETY: with no buffer the call only writes the size it needs.
        let _ = unsafe { GetKernelObjectSecurity(handle(file), parts, none, 0, &mut needed) };
        let mut buffer = aligned_buffer(needed);
        let raw = PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast());
        let size = size_in_bytes(&buffer);
        // SAFETY: `raw` points to `size` writable bytes.
        unsafe { GetKernelObjectSecurity(handle(file), parts, raw, size, &mut needed) }?;
        Ok(Self {
            raw,
            buffer: Some(buffer),
        })
    }

    pub(super) fn owner(&self) -> Result<Account<'_>> {
        let (mut owner, mut defaulted) = (PSID::default(), BOOL(0));
        // SAFETY: the descriptor is valid, and the owner points into it.
        unsafe { GetSecurityDescriptorOwner(self.raw, &mut owner, &mut defaulted) }?;
        if owner.0.is_null() {
            bail!("It has no owner.");
        }
        Ok(Account(owner, PhantomData))
    }

    /// Whether it inherits nothing from the folder around it.
    pub(super) fn is_protected(&self) -> Result<bool> {
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: the descriptor is valid.
        unsafe { GetSecurityDescriptorControl(self.raw, &mut control, &mut revision) }?;
        Ok(control & SE_DACL_PROTECTED.0 != 0)
    }

    /// The permission list. `None` when there is none, which gives everyone full access.
    pub(super) fn entries(&self) -> Result<Option<Vec<Entry<'_>>>> {
        let (mut present, mut defaulted) = (BOOL(0), BOOL(0));
        let mut list: *mut ACL = std::ptr::null_mut();
        // SAFETY: the descriptor is valid, and the list points into it.
        unsafe { GetSecurityDescriptorDacl(self.raw, &mut present, &mut list, &mut defaulted) }?;
        if !present.as_bool() || list.is_null() {
            return Ok(None);
        }
        // SAFETY: `list` is not null, so it is a valid list.
        let count = unsafe { (*list).AceCount };
        (0..u32::from(count))
            .map(|index| {
                let mut entry: *mut c_void = std::ptr::null_mut();
                // SAFETY: `list` is a valid list and `entry` is writable.
                unsafe { GetAce(list, index, &mut entry) }?;
                let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
                // SAFETY: every entry starts with a header.
                let header = unsafe { (*entry).Header };
                let access = match header.AceType {
                    // SAFETY: this type is an `ACCESS_ALLOWED_ACE`. The account starts at
                    // `SidStart` and points into this descriptor.
                    ALLOWED => unsafe {
                        Access::Allowed {
                            rights: (*entry).Mask,
                            account: Account(
                                PSID(std::ptr::addr_of_mut!((*entry).SidStart).cast()),
                                PhantomData,
                            ),
                        }
                    },
                    DENIED => Access::Denied,
                    _ => Access::Other,
                };
                Ok(Entry {
                    flags: ACE_FLAGS(header.AceFlags.into()),
                    access,
                })
            })
            .collect::<Result<_>>()
            .map(Some)
    }
}

/// `NT SERVICE\TrustedInstaller`, which has the same ID on every Windows.
pub(super) const TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// An account or group named in a descriptor, which it can't outlive.
#[derive(Clone, Copy)]
pub(super) struct Account<'a>(PSID, PhantomData<&'a Descriptor>);

impl Account<'_> {
    fn is_well_known(self, known: WELL_KNOWN_SID_TYPE) -> bool {
        // SAFETY: the account points into a descriptor that is still alive.
        unsafe { IsWellKnownSid(self.0, known) }.as_bool()
    }

    pub(super) fn is_system(self) -> bool {
        self.is_well_known(WinLocalSystemSid)
    }

    /// Whether it is the Administrators group or SYSTEM.
    pub(super) fn is_administrator(self) -> bool {
        self.is_well_known(WinBuiltinAdministratorsSid) || self.is_system()
    }

    /// Whether it is the account Windows gives its own folders to, such as Program Files.
    pub(super) fn is_trusted_installer(self) -> bool {
        let known = Descriptor::parse(&format!("O:{TRUSTED_INSTALLER}"));
        known.is_ok_and(|known| {
            // SAFETY: both accounts point into descriptors that are still alive.
            known
                .owner()
                .is_ok_and(|owner| unsafe { EqualSid(self.0, owner.0) }.is_ok())
        })
    }

    pub(super) fn name(self) -> String {
        let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
        let (mut name_len, mut domain_len) = (256, 256);
        let mut use_ = SID_NAME_USE::default();
        // SAFETY: both buffers have the lengths passed with them, and the account is valid.
        let found = unsafe {
            LookupAccountSidW(
                PCWSTR::null(),
                self.0,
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
}

/// The account running this process, as the `TOKEN_USER` Windows wrote.
pub(super) struct Person(Vec<u64>);

impl Person {
    pub(super) fn current() -> Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: `token` is writable. It is closed below.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }?;
        let mut needed = 0;
        // SAFETY: with no buffer the call only writes the size it needs.
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
        let mut buffer = aligned_buffer(needed);
        let size = size_in_bytes(&buffer);
        // SAFETY: the buffer has `size` writable bytes.
        let read = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                size,
                &mut needed,
            )
        };
        // SAFETY: the token is open, and nothing uses it after this.
        let _ = unsafe { CloseHandle(token) };
        read?;
        Ok(Self(buffer))
    }

    pub(super) fn is(&self, account: Account<'_>) -> bool {
        // SAFETY: the buffer starts with the TOKEN_USER that `current` read, and its account
        // points into the same buffer.
        let own = unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        // SAFETY: both accounts are valid.
        unsafe { EqualSid(own, account.0) }.is_ok()
    }
}

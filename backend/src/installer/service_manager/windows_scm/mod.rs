//! Windows services for the daemon and the server: registration through the Service Control
//! Manager (`sc.exe`), and the dispatcher a binary runs under when the SCM starts it. Both binaries
//! install themselves with an `install` command that calls [`register_service`], and both run
//! under [`try_dispatch`] when launched with `--service`.

#[cfg(windows)]
mod dispatch;
#[cfg(windows)]
mod register;

#[cfg(windows)]
pub use dispatch::{Dispatch, try_dispatch};
#[cfg(windows)]
pub use register::{deregister_service, is_elevated, register_service, restart_service};

/// A service to register: its id, the name Windows shows, and the command line the SCM runs.
pub struct WindowsService<'a> {
    /// The service id, such as `scanopy-daemon` or `scanopy-server`.
    pub id: &'a str,
    /// The display name in the Services console.
    pub display_name: &'a str,
    /// The quoted executable and its arguments. It includes `--service`, so the started binary
    /// runs under [`try_dispatch`].
    pub command_line: String,
    /// A service that has to be running first, such as the local PostgreSQL.
    pub depends_on: Option<&'a str>,
}

/// `%ProgramFiles%\Scanopy`, where both binaries install themselves.
pub fn program_files_dir() -> std::path::PathBuf {
    #[allow(clippy::disallowed_methods, reason = "A variable of the host")]
    let program_files =
        std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    std::path::PathBuf::from(program_files).join("Scanopy")
}

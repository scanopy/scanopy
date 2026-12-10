//! Running under the Service Control Manager. A binary the SCM launched has to connect to it,
//! report RUNNING, and stop when the SCM sends STOP, or `sc start` fails with error 1053.

use std::{
    ffi::OsString,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

const SERVICE_TYPE: ServiceType = ServiceType::OWN_PROCESS;
/// ERROR_FAILED_SERVICE_CONTROLLER_CONNECT, returned by StartServiceCtrlDispatcher when the
/// process was not launched by the SCM (it runs from a console).
const ERROR_FAILED_SERVICE_CONTROLLER_CONNECT: i32 = 1063;

/// What the service runs: it gets a receiver that resolves when the SCM sends STOP, and returns
/// once it has shut down.
type ServiceBody = Box<dyn FnOnce(oneshot::Receiver<()>) -> anyhow::Result<()> + Send>;

/// The service body and name, handed from [`try_dispatch`] to the SCM's callback, which takes no
/// arguments of ours.
static SERVICE: Mutex<Option<(&'static str, ServiceBody)>> = Mutex::new(None);

pub enum Dispatch {
    /// The SCM launched the binary and the service ran to completion (or failed).
    RanAsService(anyhow::Result<()>),
    /// Not launched by the SCM: the caller runs in the foreground.
    NotUnderScm,
}

/// Connects to the SCM and runs `body` as the service `name`. Blocks until the service stops.
/// Returns `NotUnderScm` at once when the binary runs from a console.
pub fn try_dispatch(
    name: &'static str,
    body: impl FnOnce(oneshot::Receiver<()>) -> anyhow::Result<()> + Send + 'static,
) -> Dispatch {
    *SERVICE.lock().unwrap() = Some((name, Box::new(body)));
    match service_dispatcher::start(name, ffi_service_main) {
        Ok(()) => Dispatch::RanAsService(Ok(())),
        Err(windows_service::Error::Winapi(io))
            if io.raw_os_error() == Some(ERROR_FAILED_SERVICE_CONTROLLER_CONNECT) =>
        {
            Dispatch::NotUnderScm
        }
        Err(e) => Dispatch::RanAsService(Err(e.into())),
    }
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let Some((name, body)) = SERVICE.lock().unwrap().take() else {
        return;
    };
    // Errors here can't reach the SCM meaningfully, and stderr is discarded under the SCM, so log
    // them too: the service's log file is the only place an operator can see why it stopped.
    if let Err(e) = run_service(name, body) {
        tracing::error!("{name} stopped with an error: {e:#}");
        eprintln!("{name} service error: {e}");
    }
}

fn run_service(name: &'static str, body: ServiceBody) -> anyhow::Result<()> {
    // Bridge the SCM STOP control (delivered on an SCM thread) to the async shutdown future.
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let shutdown_tx = Arc::new(Mutex::new(Some(shutdown_tx)));

    let event_handler = {
        let shutdown_tx = shutdown_tx.clone();
        move |control_event| -> ServiceControlHandlerResult {
            match control_event {
                ServiceControl::Stop => {
                    if let Some(tx) = shutdown_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    ServiceControlHandlerResult::NoError
                }
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                _ => ServiceControlHandlerResult::NotImplemented,
            }
        }
    };

    // The name only matters for shared-process services. Ours are OWN_PROCESS, so the SCM
    // ignores it, but the API still requires one.
    let status_handle = service_control_handler::register(name, event_handler)?;

    // Report RUNNING promptly so the SCM start handshake succeeds. Connecting and retrying happen
    // afterwards inside `body` and must not block this.
    status_handle.set_service_status(ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    let result = body(shutdown_rx);

    // Always report STOPPED so the SCM doesn't leave the service stuck in STOP_PENDING.
    status_handle.set_service_status(ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(if result.is_ok() { 0 } else { 1 }),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    result
}

//! The setup tools against a stand-in Scanopy server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, Uri};
use serde_json::{Value, json};
use strum::IntoEnumIterator;
use uuid::Uuid;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ClientConfig, ElicitRequestParams, ElicitResult,
    ElicitationAction, ProtocolVersion,
};
use rmcp::service::{RequestContext, RunningService};
use rmcp::{
    ClientHandler, ClientLifecycleMode, ClientServiceExt, ErrorData, RoleClient, ServiceExt,
};

use super::server::Progress;
use super::{daemon, server};
use crate::installer::mcp::connection::{Connection, Server};
use crate::installer::mcp::proxy::Proxy;
use crate::server::billing::plans::get_self_hosted_standard_plan;
use crate::server::daemons::r#impl::api::DaemonResponse;
use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::daemons::r#impl::install_artifacts::{
    DownloadSource, InstallCommandType, build_install_artifacts,
};
use crate::server::daemons::r#impl::version::DaemonVersionPolicy;
use crate::server::license::install_artifacts::build_server_install_artifacts_with_license_server;
use crate::server::mcp::tool_routes::ToolRoute;

const SECRET: &str = "the-secret-key";
const CHANGE: &str = "move-to-SelfHostedStandard-pay-now";
const PLAN_PAGE: &str = "https://scanopy.test/?modal=billing-plan&plan=SelfHostedStandard";
const PAY_PAGE: &str = "https://invoice.stripe.test/pay";
const NEWER_PREREQUISITE: &str = "from_a_newer_server";

#[derive(Default)]
struct Scanopy {
    calls: Vec<(ToolRoute, Value)>,
    has_moved: bool,
    /// The preview once the plan has changed.
    left_after_move: Value,
    /// Questions the setup asks beside the one about the plan.
    more_questions: Vec<String>,
    payment_is_open: bool,
}

impl Scanopy {
    fn count(&self, route: ToolRoute) -> usize {
        self.calls
            .iter()
            .filter(|(called, _)| *called == route)
            .count()
    }

    fn answer(&mut self, route: ToolRoute, body: &Value) -> (StatusCode, Value) {
        let data = match route {
            ToolRoute::PreviewServerSetup if self.has_moved => self.left_after_move.clone(),
            ToolRoute::PreviewServerSetup => json!({
                "name": CHANGE,
                "questions": ([&["Pay now?".to_string()], self.more_questions.as_slice()].concat()),
                "effects": ["Charges you now."],
                "link": PLAN_PAGE,
                "plan": get_self_hosted_standard_plan(),
            }),
            ToolRoute::ChoosePlan if self.payment_is_open => {
                let error = json!({ "error": "Not finished.", "params": { "url": PAY_PAGE } });
                return (StatusCode::PAYMENT_REQUIRED, error);
            }
            ToolRoute::ChoosePlan => {
                self.has_moved = true;
                json!("Plan changed.")
            }
            ToolRoute::CreateLicenseKey => json!({ "key": SECRET }),
            ToolRoute::ServerInstallCommand => {
                let settings = serde_json::from_value(body.clone()).unwrap();
                let made = build_server_install_artifacts_with_license_server(
                    &settings,
                    DownloadSource::Scarf,
                    None,
                );
                let mut made = serde_json::to_value(made).unwrap();
                // A prerequisite that only a newer server knows.
                let requires = made["compose"]["install_requires"].as_array_mut();
                requires
                    .unwrap()
                    .push(json!({ "type": NEWER_PREREQUISITE }));
                made
            }
            ToolRoute::SaveServerSetup | ToolRoute::Server => {
                json!({ "id": Uuid::nil(), "last_seen_at": null })
            }
            ToolRoute::ProvisionDaemon => {
                let daemon = crate::tests::daemon(&Uuid::nil(), &Uuid::nil());
                let daemon = DaemonResponse::new(
                    daemon,
                    DaemonVersionPolicy::default().evaluate(None),
                    vec![],
                    false,
                );
                json!({ "daemon": daemon, "daemon_api_key": SECRET })
            }
            ToolRoute::DaemonInstallCommand => {
                let daemon = crate::tests::daemon(&Uuid::nil(), &Uuid::nil());
                let made = build_install_artifacts(
                    "https://scanopy.test",
                    &daemon,
                    None,
                    &[],
                    InstallCommandType::Install,
                    DownloadSource::Scarf,
                );
                serde_json::to_value(made).unwrap()
            }
            ToolRoute::Daemon => json!({ "last_seen": null }),
            _ => unreachable!("no setup tool calls {route:?}"),
        };
        (StatusCode::OK, json!({ "data": data }))
    }
}

async fn serve(scanopy: Arc<Mutex<Scanopy>>) -> Arc<Server> {
    let app = Router::new().fallback(move |method: Method, uri: Uri, body: String| async move {
        let route = ToolRoute::iter()
            .filter(|route| route.method() == method)
            .find(|route| {
                let id = uri.path().split('/').find_map(|part| part.parse().ok());
                route.path(id) == uri.path()
            })
            .unwrap();
        let body: Value = serde_json::from_str(&body).unwrap_or_default();
        let mut scanopy = scanopy.lock().unwrap();
        scanopy.calls.push((route, body.clone()));
        let (status, answer) = scanopy.answer(route, &body);
        (status, answer.to_string())
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let connection = Connection {
        server_url: format!("http://{address}").parse().unwrap(),
        key: "scp_m_test".to_string(),
        accepted_certificate: None,
    };
    Arc::new(connection.open().unwrap())
}

/// Over SSH, since a server installs only on Linux or Windows and these tests run on macOS too.
fn setup() -> server::SetupServerArgs {
    let args = json!({ "method": "compose", "ssh_host": "root@10.0.0.5" });
    serde_json::from_value(args).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    Fails,
    NeverAnswers,
}

/// An AI agent's app: the MCP client a user answers dialogs in.
#[derive(Clone)]
struct App {
    /// The user's answer. None is an app without dialogs.
    answers: Option<ElicitationAction>,
    /// The user's answer to every question after the first, when it differs.
    then: Option<ElicitationAction>,
    /// What the app does in place of answering.
    fault: Option<Fault>,
    protocol: ProtocolVersion,
    shown: Arc<Mutex<Vec<String>>>,
}

impl App {
    fn new(answers: Option<ElicitationAction>) -> Self {
        Self {
            answers,
            then: None,
            fault: None,
            protocol: ProtocolVersion::V_2025_06_18,
            shown: Arc::default(),
        }
    }
}

impl ClientHandler for App {
    fn get_info(&self) -> ClientConfig {
        let mut info = ClientConfig::default();
        info.protocol_version = self.protocol.clone();
        info.capabilities.elicitation = self.answers.as_ref().map(|_| Default::default());
        info
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        let ElicitRequestParams::FormElicitationParams { message, .. } = request else {
            return Err(ErrorData::internal_error("not a form", None));
        };
        let is_first = {
            let mut shown = self.shown.lock().unwrap();
            shown.push(message);
            shown.len() == 1
        };
        match self.fault {
            Some(Fault::Fails) => return Err(ErrorData::internal_error("no dialog", None)),
            Some(Fault::NeverAnswers) => std::future::pending().await,
            None => {}
        }
        let then = self.then.clone().filter(|_| !is_first);
        Ok(ElicitResult::new(then.or(self.answers.clone()).unwrap()))
    }
}

/// Calls `scanopy_setup_server` from `app` and returns the text the agent reads.
async fn call_setup(scanopy: Arc<Server>, app: &App) -> String {
    send_setup(scanopy, app, setup_call("root@10.0.0.5")).await
}

fn setup_call(ssh_host: &str) -> CallToolRequestParams {
    let mut call = CallToolRequestParams::new("scanopy_setup_server");
    call.arguments = json!({ "method": "compose", "ssh_host": ssh_host })
        .as_object()
        .cloned();
    call
}

/// `app`, talking to a `scanopy mcp`.
async fn connect(scanopy: Arc<Server>, app: &App) -> RunningService<RoleClient, App> {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    // In the newer kind of session, this side is ready only once the app's first call arrives.
    tokio::spawn(async move {
        let proxy = Proxy::new(scanopy).serve(ours).await.unwrap();
        proxy.waiting().await.unwrap();
    });
    // `serve` opens the older kind of session, whatever version the app names.
    let lifecycle = if app.protocol >= ProtocolVersion::V_2026_07_28 {
        ClientLifecycleMode::Discover {
            preferred_versions: vec![app.protocol.clone()],
        }
    } else {
        ClientLifecycleMode::Initialize
    };
    let client = app.clone().serve_with_lifecycle(theirs, lifecycle);
    in_time(client).await.unwrap()
}

/// What `call` came to. A dialog waits 3 seconds in tests, so a longer wait is a hang.
async fn in_time<T>(call: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(15), call)
        .await
        .expect("no answer after 15 seconds")
}

async fn send_setup(scanopy: Arc<Server>, app: &App, call: CallToolRequestParams) -> String {
    let client = connect(scanopy, app).await;
    let result = in_time(client.call_tool(call)).await.unwrap();
    serde_json::to_value(result).unwrap()["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The file `answer`'s command reads the key from.
fn key_file(answer: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join("scanopy-setup-tests");
    let start = answer.find(folder.to_str().unwrap()).unwrap();
    let end = start + folder.to_str().unwrap().len() + 1 + Uuid::nil().to_string().len();
    answer[start..end].into()
}

#[tokio::test]
async fn a_server_setup_changes_nothing_until_the_user_agrees_to_that_change() {
    let scanopy = Arc::new(Mutex::new(Scanopy::default()));
    let scanopy_api = serve(scanopy.clone()).await;
    for agreed in [None, Some("start-trial-until-2020-01-01".to_string())] {
        let progress = server::set_up(scanopy_api.clone(), &setup(), agreed).await;
        let Progress::NeedsAgreement(change) = progress.unwrap() else {
            panic!("went on without the user");
        };
        assert_eq!(change.name, CHANGE);
    }
    let scanopy = scanopy.lock().unwrap();
    assert_eq!(scanopy.count(ToolRoute::PreviewServerSetup), 2);
    assert_eq!(scanopy.calls.len(), 2, "{:?}", scanopy.calls);
}

#[tokio::test]
async fn repeating_an_agreed_setup_buys_the_plan_once_and_shows_no_key() {
    let scanopy = Arc::new(Mutex::new(Scanopy::default()));
    let scanopy_api = serve(scanopy.clone()).await;
    for _ in 0..2 {
        let answer = server::set_up(scanopy_api.clone(), &setup(), Some(CHANGE.to_string())).await;
        let Progress::Ready(answer) = answer.unwrap() else {
            panic!("asked again");
        };
        let answer = answer.to_string();
        assert!(!answer.contains(SECRET), "{answer}");
        assert!(answer.contains(NEWER_PREREQUISITE), "{answer}");
        let file = key_file(&answer);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SECRET);
        std::fs::remove_file(file).unwrap();
    }
    let scanopy = scanopy.lock().unwrap();
    assert_eq!(scanopy.count(ToolRoute::ChoosePlan), 1);
    let mut calls = scanopy.calls.iter();
    // Each step carries the agreement, for the server to check.
    for step in [
        ToolRoute::ChoosePlan,
        ToolRoute::CreateLicenseKey,
        ToolRoute::SaveServerSetup,
    ] {
        let (_, sent) = calls.find(|(r, _)| *r == step).unwrap();
        assert_eq!(sent["agreed"]["change"], CHANGE, "{step:?}");
    }
}

/// An effect that appears while the plan changes goes to the user before a key is issued.
#[tokio::test]
async fn an_effect_that_appears_after_the_plan_change_stops_the_setup() {
    let scanopy = Arc::new(Mutex::new(Scanopy {
        left_after_move: json!({
            "name": "replace-license-key",
            "questions": ["Replace the license key?"],
            "effects": ["Replaces the license key."],
            "link": PLAN_PAGE,
            "plan": null,
        }),
        ..Default::default()
    }));
    let scanopy_api = serve(scanopy.clone()).await;
    let answer = server::set_up(scanopy_api, &setup(), Some(CHANGE.to_string())).await;
    let Progress::NeedsAgreement(change) = answer.unwrap() else {
        panic!("went on without the user");
    };
    assert_eq!(change.name, "replace-license-key");
    let scanopy = scanopy.lock().unwrap();
    assert_eq!(scanopy.count(ToolRoute::ChoosePlan), 1);
    assert_eq!(scanopy.count(ToolRoute::CreateLicenseKey), 0);
}

#[tokio::test]
async fn an_unfinished_payment_issues_no_key_and_names_the_page_to_pay_on() {
    let scanopy = Arc::new(Mutex::new(Scanopy {
        payment_is_open: true,
        ..Default::default()
    }));
    let scanopy_api = serve(scanopy.clone()).await;
    let refused = server::set_up(scanopy_api, &setup(), Some(CHANGE.to_string())).await;
    let Err(refused) = refused else {
        panic!("went on without the payment");
    };
    assert!(refused.to_string().contains(PAY_PAGE));
    assert_eq!(
        scanopy.lock().unwrap().count(ToolRoute::CreateLicenseKey),
        0
    );
}

#[tokio::test]
async fn a_daemons_key_is_in_a_file_and_not_in_the_answer() {
    let scanopy_api = serve(Arc::default()).await;
    for ssh_host in [None, Some("root@10.0.0.5")] {
        let os = ssh_host.map(|_| DaemonOs::Linux);
        for docker in [false, true] {
            // Docker on this machine writes a compose file in the user's home folder.
            if docker && ssh_host.is_none() {
                continue;
            }
            let args = daemon::SetupDaemonArgs {
                site_id: Uuid::nil(),
                name: "edge".to_string(),
                os,
                ssh_host: ssh_host.map(str::to_string),
                docker,
                credentials: vec![],
                server_calls_daemon_at: None,
                listen_port: None,
                daemon_id: None,
            };
            let answer = daemon::set_up(scanopy_api.clone(), args).await;
            let answer = answer.unwrap().to_string();
            assert!(!answer.contains(SECRET), "{answer}");
            let file = key_file(&answer);
            assert!(std::fs::read_to_string(&file).unwrap().contains(SECRET));
            std::fs::remove_file(file).unwrap();
        }
    }
}

#[tokio::test]
async fn the_port_behind_a_reverse_proxy_reaches_the_server() {
    for listen_port in [Some(60073), None] {
        let scanopy = Arc::<Mutex<Scanopy>>::default();
        let mut args = json!({
            "site_id": Uuid::nil(),
            "name": "edge",
            "os": DaemonOs::Linux,
            "ssh_host": "root@10.0.0.5",
            "server_calls_daemon_at": "https://edge.example",
        });
        if let Some(port) = listen_port {
            args["listen_port"] = json!(port);
        }
        let args = serde_json::from_value(args).unwrap();
        let answer = daemon::set_up(serve(scanopy.clone()).await, args).await;
        std::fs::remove_file(key_file(&answer.unwrap().to_string())).unwrap();
        let sent = scanopy.lock().unwrap().calls[0].1["listen_port"].clone();
        assert_eq!(sent, json!(listen_port));
    }
}

#[tokio::test]
async fn a_port_without_a_reverse_proxy_is_refused_before_the_daemon_exists() {
    let no_proxy = [None, Some("http://10.0.0.5:60073")];
    let daemons = [None, Some(Uuid::new_v4())];
    for (address, daemon_id) in itertools::iproduct!(no_proxy, daemons) {
        let scanopy = Arc::<Mutex<Scanopy>>::default();
        let args = json!({
            "site_id": Uuid::nil(),
            "name": "edge",
            "os": DaemonOs::Linux,
            "ssh_host": "root@10.0.0.5",
            "listen_port": 60074,
            "server_calls_daemon_at": address,
            "daemon_id": daemon_id,
        });
        let args = serde_json::from_value(args).unwrap();
        let refused = daemon::set_up(serve(scanopy.clone()).await, args).await;
        assert!(refused.is_err());
        assert!(scanopy.lock().unwrap().calls.is_empty());
    }
}

/// Only the user's yes, in a dialog with Scanopy's own text, changes the plan. It works the same
/// in an app that answers during the call and in one that repeats the call with the answer.
#[tokio::test]
async fn only_the_users_yes_in_the_dialog_changes_the_plan() {
    use ElicitationAction::{Accept, Cancel, Decline};
    for protocol in [ProtocolVersion::V_2025_06_18, ProtocolVersion::V_2026_07_28] {
        for action in [Some(Accept), Some(Decline), Some(Cancel), None] {
            let scanopy = Arc::new(Mutex::new(Scanopy::default()));
            let app = App {
                protocol: protocol.clone(),
                ..App::new(action.clone())
            };
            let answer = call_setup(serve(scanopy.clone()).await, &app).await;
            let case = format!("{protocol:?} {action:?}: {answer}");

            let scanopy = scanopy.lock().unwrap();
            let bought = usize::from(action == Some(Accept));
            assert_eq!(scanopy.count(ToolRoute::ChoosePlan), bought, "{case}");
            assert_eq!(scanopy.count(ToolRoute::CreateLicenseKey), bought, "{case}");
            let shown = app.shown.lock().unwrap();
            assert_eq!(shown.len(), usize::from(action.is_some()), "{case}");
            assert!(shown.iter().all(|text| text == "Pay now?"), "{case}");
            // The page where the user can make the change, unless they said no to it.
            let has_link = matches!(action, Some(Cancel) | None);
            assert_eq!(answer.contains(PLAN_PAGE), has_link, "{case}");
            if action == Some(Accept) {
                std::fs::remove_file(key_file(&answer)).unwrap();
            }
        }
    }
}

/// A call can't claim a yes the user never gave: only Scanopy's own record of a dialog counts.
#[tokio::test]
async fn a_call_that_writes_its_own_agreement_changes_nothing() {
    let scanopy = Arc::new(Mutex::new(Scanopy::default()));
    let app = App {
        protocol: ProtocolVersion::V_2026_07_28,
        ..App::new(Some(ElicitationAction::Decline))
    };
    let mut call = setup_call("root@10.0.0.5");
    call.request_state = Some(json!({ "change": CHANGE, "questions": 0 }).to_string());
    call.input_responses = Some(Default::default());
    send_setup(serve(scanopy.clone()).await, &app, call).await;
    assert_eq!(app.shown.lock().unwrap().len(), 1);
    assert_eq!(scanopy.lock().unwrap().count(ToolRoute::ChoosePlan), 0);
}

/// A yes to one setup doesn't count for a setup with other arguments.
#[tokio::test]
async fn a_yes_counts_only_for_the_call_it_was_given_to() {
    for (host, bought) in [("root@10.0.0.6", 0), ("root@10.0.0.5", 1)] {
        let scanopy = Arc::new(Mutex::new(Scanopy::default()));
        let app = App {
            protocol: ProtocolVersion::V_2026_07_28,
            ..App::new(Some(ElicitationAction::Accept))
        };
        let client = connect(serve(scanopy.clone()).await, &app).await;
        let asked = in_time(client.call_tool_once(setup_call("root@10.0.0.5"))).await;
        let CallToolResponse::InputRequired(asked) = asked.unwrap() else {
            panic!("the setup asked nothing");
        };
        let accept = json!(ElicitResult::new(ElicitationAction::Accept));
        let questions = asked.input_requests.unwrap_or_default().into_keys();

        let mut call = setup_call(host);
        call.request_state = asked.request_state;
        call.input_responses = Some(questions.map(|name| (name, accept.clone())).collect());
        let answer = in_time(client.call_tool_once(call)).await.unwrap();
        let asks_again = matches!(answer, CallToolResponse::InputRequired(_));
        assert_eq!(asks_again, bought == 0, "{host}");
        let calls = scanopy.lock().unwrap().count(ToolRoute::ChoosePlan);
        assert_eq!(calls, bought, "{host}");
        if let CallToolResponse::Complete(answer) = answer {
            std::fs::remove_file(key_file(&json!(answer).to_string())).unwrap();
        }
    }
}

/// A setup with two questions needs a yes to both before anything changes.
#[tokio::test]
async fn one_yes_of_two_changes_nothing() {
    use ElicitationAction::{Accept, Cancel, Decline};
    for protocol in [ProtocolVersion::V_2025_06_18, ProtocolVersion::V_2026_07_28] {
        for (first, then) in [
            (Accept, Accept),
            (Accept, Decline),
            (Accept, Cancel),
            (Decline, Accept),
        ] {
            let scanopy = Arc::new(Mutex::new(Scanopy {
                more_questions: vec!["Replace the license key?".to_string()],
                ..Default::default()
            }));
            let app = App {
                protocol: protocol.clone(),
                then: Some(then.clone()),
                ..App::new(Some(first.clone()))
            };
            let answer = call_setup(serve(scanopy.clone()).await, &app).await;
            let case = format!("{protocol:?} {first:?} {then:?}: {answer}");
            let agreed = first == Accept && then == Accept;
            let scanopy = scanopy.lock().unwrap();
            for step in [ToolRoute::ChoosePlan, ToolRoute::CreateLicenseKey] {
                assert_eq!(scanopy.count(step), usize::from(agreed), "{case}");
            }
            if agreed {
                assert_eq!(app.shown.lock().unwrap().len(), 2, "{case}");
                std::fs::remove_file(key_file(&answer)).unwrap();
            }
        }
    }
}

/// A dialog that breaks or goes unanswered is no yes, whatever the app would have answered.
#[tokio::test]
async fn a_dialog_without_an_answer_changes_nothing() {
    for fault in [Fault::Fails, Fault::NeverAnswers] {
        let scanopy = Arc::new(Mutex::new(Scanopy::default()));
        let app = App {
            fault: Some(fault),
            ..App::new(Some(ElicitationAction::Accept))
        };
        let answer = call_setup(serve(scanopy.clone()).await, &app).await;
        assert!(answer.contains(PLAN_PAGE), "{fault:?}: {answer}");
        let scanopy = scanopy.lock().unwrap();
        assert_eq!(scanopy.count(ToolRoute::ChoosePlan), 0, "{fault:?}");
    }
}

/// A yes covers what the dialog showed. What appears after it is asked for in a second dialog.
#[tokio::test]
async fn an_effect_that_appears_after_the_yes_is_asked_for_too() {
    let scanopy = Arc::new(Mutex::new(Scanopy {
        left_after_move: json!({
            "name": "replace-license-key",
            "questions": ["Replace the license key?"],
            "effects": ["Replaces the license key."],
            "link": PLAN_PAGE,
            "plan": null,
        }),
        ..Default::default()
    }));
    let app = App::new(Some(ElicitationAction::Accept));
    let answer = call_setup(serve(scanopy.clone()).await, &app).await;
    std::fs::remove_file(key_file(&answer)).unwrap();
    let shown = app.shown.lock().unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1], "Replace the license key?");
    assert_eq!(scanopy.lock().unwrap().count(ToolRoute::ChoosePlan), 1);
}

//! Terms-update notices from the dispatch pass against a real database: who is sent a terms
//! update, and that each user is sent it once.

use std::path::Path;

use chrono::Days;
use email_address::EmailAddress;
use uuid::Uuid;

use super::email_dispatch::{dispatch_for, dispatch_with};
use super::self_hosted_license_emails::{campaign, email_service_with};
use super::self_hosted_licensing::{create_org, test_state_with_email_dir};
use super::user;
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_standard_plan};
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::dispatch::EmailDispatchService;
use crate::server::email::messages::Email;
use crate::server::email::transport::EmailTransport;
use crate::server::email::transport::SES_MESSAGE_TAGS;
use crate::server::release_notes::terms::TermsCatalog;
use crate::server::release_notes::terms::tests::terms_file;
use crate::server::shared::services::traits::CrudService;
use crate::server::users::r#impl::base::User;

/// One update, written today and taking effect in 40 days.
fn catalog() -> &'static TermsCatalog {
    let today = crate::server::shared::clock::now().date_naive();
    let effective = today + Days::new(40);
    Box::leak(Box::new(TermsCatalog::from_files([terms_file(
        &effective.to_string(),
        &today.to_string(),
    )])))
}

/// A dispatcher for `deployment_type` that reads its terms updates from [`catalog`].
fn dispatcher(
    state: &AppState,
    dir: &Path,
    deployment_type: DeploymentType,
) -> EmailDispatchService {
    dispatch_for(state, dir, deployment_type).with_terms_catalog(catalog())
}

async fn create_user(state: &AppState, organization_id: Uuid, email: &str, verified: bool) -> User {
    let mut user = user(&organization_id);
    user.base.email = EmailAddress::new_unchecked(email);
    user.base.email_verified = verified;
    state
        .services
        .user_service
        .create(user, AuthenticatedEntity::System)
        .await
        .unwrap()
}

/// The terms notices the logging transport wrote, one per send.
fn notices(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "html"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .filter(|html| html.contains(&campaign("terms_update")))
        .collect()
}

/// A verified user is sent the update once, with the SES tags that record
/// who got which version; an unverified one is sent nothing; a second pass
/// sends nothing more.
#[tokio::test]
async fn each_verified_user_is_sent_an_update_once() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let verified = create_user(&state, org.id, "verified@example.test", true).await;
    create_user(&state, org.id, "unverified@example.test", false).await;

    let dispatch = dispatcher(&state, dir.path(), DeploymentType::Cloud);
    let now = crate::server::shared::clock::now();
    let today = now.date_naive();
    for _ in 0..2 {
        dispatch.run_pass(now).await.unwrap();
    }

    let sent = notices(dir.path());
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("To: verified@example.test"));
    let tags = sent[0]
        .lines()
        .find(|line| line.starts_with(SES_MESSAGE_TAGS))
        .expect("a cloud send carries SES tags");
    assert!(tags.contains(&verified.id.to_string()));
    assert!(tags.contains("terms_version="));

    let reloaded = state
        .services
        .user_service
        .get_by_id(&verified.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        reloaded.base.terms_notice_version,
        Some(today + Days::new(40))
    );
}

/// Containers running a pass at the same moment send each user one notice.
#[tokio::test]
async fn concurrent_passes_send_once() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    create_user(&state, org.id, "owner@example.test", true).await;

    let dispatchers: Vec<_> = (0..4)
        .map(|_| dispatcher(&state, dir.path(), DeploymentType::Cloud))
        .collect();
    let now = crate::server::shared::clock::now();
    let results =
        futures::future::join_all(dispatchers.iter().map(|dispatch| dispatch.run_pass(now))).await;
    for result in results {
        result.unwrap();
    }

    assert_eq!(notices(dir.path()).len(), 1);
}

/// The org that bought a self-hosted licence is locked out of the cloud app
/// but still bound by the terms, so its users are sent the notice.
#[tokio::test]
async fn a_licensee_locked_out_of_the_cloud_app_is_sent_the_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    create_user(&state, org.id, "licensee@example.test", true).await;

    dispatcher(&state, dir.path(), DeploymentType::Cloud)
        .run_pass(crate::server::shared::clock::now())
        .await
        .unwrap();

    assert_eq!(notices(dir.path()).len(), 1);
}

/// A self-hosted server's users have no agreement with Scanopy LLC.
#[tokio::test]
async fn a_self_hosted_server_sends_no_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    create_user(&state, org.id, "admin@example.test", true).await;

    for deployment in [DeploymentType::Commercial, DeploymentType::Community] {
        dispatcher(&state, dir.path(), deployment)
            .run_pass(crate::server::shared::clock::now())
            .await
            .unwrap();
    }

    assert!(notices(dir.path()).is_empty());
}

/// A relay that answers every send with a 451 (try again later), as SES does past its daily quota.
pub(super) struct DeferringRelay;

#[async_trait::async_trait]
impl EmailTransport for DeferringRelay {
    async fn send(
        &self,
        _to: EmailAddress,
        _email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        let error = smtp_error(451).await;
        assert!(error.is_transient(), "{error}");
        Err(error.into())
    }
}

/// A relay that fails every send in a way that isn't "try again later".
pub(super) enum RefusingRelay {
    /// Nothing listens on its port.
    Unreachable,
    /// It answers MAIL with this SMTP code.
    Reply(u16),
}

#[async_trait::async_trait]
impl EmailTransport for RefusingRelay {
    async fn send(
        &self,
        _to: EmailAddress,
        _email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        Err(match self {
            Self::Unreachable => {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                let port = listener.local_addr()?.port();
                drop(listener);
                send_through(port).await
            }
            Self::Reply(code) => smtp_error(*code).await,
        }
        .into())
    }
}

/// A real SMTP error, from a listener that greets, accepts EHLO and refuses MAIL with `code`.
/// lettre builds its errors only from a relay's replies.
async fn smtp_error(code: u16) -> lettre::transport::smtp::Error {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (read, mut write) = socket.into_split();
        let mut lines = BufReader::new(read).lines();
        write.write_all(b"220 relay.test ESMTP\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            let reply = match line.get(..4).map(str::to_ascii_uppercase).as_deref() {
                Some("EHLO") => "250 relay.test\r\n".to_string(),
                Some("QUIT") => "221 bye\r\n".to_string(),
                _ => format!("{code} refused\r\n"),
            };
            write.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    send_through(port).await
}

/// The error of sending through the local relay on `port`.
async fn send_through(port: u16) -> lettre::transport::smtp::Error {
    use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

    #[allow(clippy::disallowed_methods)] // a local listener, not an outbound connection
    let mailer = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
        .port(port)
        .build();
    let message = Message::builder()
        .from("from@example.test".parse().unwrap())
        .to("to@example.test".parse().unwrap())
        .body(String::new())
        .unwrap();
    mailer.send(message).await.unwrap_err()
}

/// A notice the relay defers is sent by the next pass: the pass stops, and the user it was
/// sending to stays due.
#[tokio::test]
async fn a_notice_the_relay_defers_is_sent_on_the_next_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(None).await;
    let org = create_org(&state, get_enterprise_plan(), None).await;
    let user = create_user(&state, org.id, "deferred@example.test", true).await;
    let now = crate::server::shared::clock::now();

    dispatch_with(
        &state,
        email_service_with(&state, Box::new(DeferringRelay), DeploymentType::Cloud),
    )
    .with_terms_catalog(catalog())
    .run_pass(now)
    .await
    .unwrap();
    let reloaded = state
        .services
        .user_service
        .get_by_id(&user.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reloaded.base.terms_notice_version, None);

    dispatcher(&state, dir.path(), DeploymentType::Cloud)
        .run_pass(now)
        .await
        .unwrap();
    assert_eq!(notices(dir.path()).len(), 1);
}

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{
        Attachment, Mailbox, MessageBuilder, MultiPart, SinglePart,
        header::{ContentType, Header, HeaderName, HeaderValue},
    },
    transport::smtp::{authentication::Credentials, client::Tls},
};

use anyhow::{Error, anyhow};
use async_trait::async_trait;
use email_address::EmailAddress;

use super::{
    messages::Email,
    transport::{EmailTransport, SES_MESSAGE_TAGS},
};
use crate::server::metrics::dependency::{Dependency, observe};
use crate::server::shared::trusted_ca::{TrustedCaBundle, is_untrusted_certificate};

/// Extra guidance for a failure where we never got a reply out of the server.
///
/// Port 465 means implicit TLS, and it is what we fall back to when
/// `SCANOPY_SMTP_PORT` is unset. Providers that accept submission only on 587 with
/// STARTTLS — Microsoft 365 among them — do not listen on 465 at all, so the connection
/// dies before authentication is ever attempted and the operator sees a failure that
/// looks nothing like a port mismatch. Say so, but only when the shoe fits: on 587 the
/// hint would send them the wrong way.
fn implicit_tls_hint(port: Option<u16>, got_reply: bool) -> &'static str {
    if got_reply || !matches!(port, None | Some(465)) {
        return "";
    }
    " The configured port is 465, which means implicit TLS (this is the default when \
     SCANOPY_SMTP_PORT is unset). Servers that accept submission only on 587 with STARTTLS will \
     not answer there — if yours is one of them, set SCANOPY_SMTP_PORT=587."
}

/// `List-Unsubscribe: <url>` (RFC 2369). lettre has no typed header for it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListUnsubscribe(String);

impl Header for ListUnsubscribe {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str("List-Unsubscribe")
    }

    fn parse(s: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let url = s
            .trim()
            .strip_prefix('<')
            .and_then(|rest| rest.strip_suffix('>'))
            .ok_or("List-Unsubscribe must be a <url>")?;
        Ok(Self(url.to_string()))
    }

    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), format!("<{}>", self.0))
    }
}

/// `List-Unsubscribe-Post: List-Unsubscribe=One-Click` (RFC 8058), which tells a
/// mail client it may unsubscribe with a single POST to the `List-Unsubscribe` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListUnsubscribePost;

impl ListUnsubscribePost {
    const VALUE: &'static str = "List-Unsubscribe=One-Click";
}

impl Header for ListUnsubscribePost {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str("List-Unsubscribe-Post")
    }

    fn parse(s: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if s.trim() == Self::VALUE {
            Ok(Self)
        } else {
            Err("List-Unsubscribe-Post must be List-Unsubscribe=One-Click".into())
        }
    }

    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), Self::VALUE.to_string())
    }
}

/// `X-SES-MESSAGE-TAGS: name=value, ...`. SES reads it for event publishing and
/// strips it before delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SesMessageTags(String);

impl Header for SesMessageTags {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str(SES_MESSAGE_TAGS)
    }

    fn parse(s: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(s.trim().to_string()))
    }

    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), self.0.clone())
    }
}

/// Add the SES message tags header, if there are tags.
fn with_ses_tags(builder: MessageBuilder, ses_tags: Option<&str>) -> MessageBuilder {
    match ses_tags {
        Some(tags) => builder.header(SesMessageTags(tags.to_string())),
        None => builder,
    }
}

/// Add the unsubscribe headers for `unsubscribe_url`, if there is one. RFC 8058
/// requires the one-click URL to be HTTPS, so a plain-HTTP self-host gets only
/// `List-Unsubscribe`, which mail clients open in a browser.
fn with_unsubscribe_headers(
    builder: MessageBuilder,
    unsubscribe_url: Option<&str>,
) -> MessageBuilder {
    let Some(url) = unsubscribe_url else {
        return builder;
    };
    let builder = builder.header(ListUnsubscribe(url.to_string()));
    if url.starts_with("https://") {
        builder.header(ListUnsubscribePost)
    } else {
        builder
    }
}

/// The message body: the plain and HTML alternatives, the HTML in a `related` part with its inline
/// images when it has any, all in a `mixed` part with the attachments when it has any.
fn mime_body(email: &dyn Email, base_url: &str, self_hosted: bool) -> Result<MultiPart, Error> {
    let html = email.render_html(base_url, self_hosted);
    let text = email.render_text(base_url, self_hosted);

    let inline_images = email.inline_images();
    let body_alternative = if inline_images.is_empty() {
        MultiPart::alternative()
            .singlepart(SinglePart::plain(text))
            .singlepart(SinglePart::html(html))
    } else {
        let png = ContentType::parse("image/png").map_err(|e| anyhow!("{e}"))?;
        let mut related = MultiPart::related().singlepart(SinglePart::html(html));
        for image in inline_images {
            related = related.singlepart(
                Attachment::new_inline(image.content_id).body(image.bytes.to_vec(), png.clone()),
            );
        }
        MultiPart::alternative()
            .singlepart(SinglePart::plain(text))
            .multipart(related)
    };

    // With no attachments, send the plain/HTML alternative directly. With
    // attachments, wrap it in a `mixed` part and append each file.
    let attachments = email.attachments();
    if attachments.is_empty() {
        return Ok(body_alternative);
    }
    let mut mixed = MultiPart::mixed().multipart(body_alternative);
    for a in attachments {
        let content_type = ContentType::parse(&a.content_type)
            .map_err(|e| anyhow!("Invalid attachment content type: {}", e))?;
        mixed = mixed.singlepart(Attachment::new(a.filename).body(a.bytes, content_type));
    }
    Ok(mixed)
}

/// SMTP-based email transport (lettre), used whenever `SCANOPY_EMAIL_LOG_DIR`
/// is not set.
pub struct SmtpEmailProvider {
    mailer: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    /// Kept for diagnostics only: a send failure is useless to an operator without
    /// knowing which server and port it was talking to.
    relay: String,
    port: Option<u16>,
}

impl SmtpEmailProvider {
    pub fn new(
        smtp_username: String,
        smtp_password: String,
        smtp_email: String,
        smtp_relay: String,
        smtp_port: Option<u16>,
        trusted_ca: Option<&TrustedCaBundle>,
    ) -> Result<Self, Error> {
        let creds = Credentials::new(smtp_username, smtp_password);

        // Port 465 (or unset) uses implicit TLS (SMTPS) via `relay`, preserving
        // the historical default. Any other port uses STARTTLS, which is what
        // submission ports like 587 and 25 expect.
        let mut builder = match smtp_port {
            None | Some(465) => AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp_relay)
                .map_err(|e| anyhow!("Failed to create SMTP transport: {}", e))?,
            Some(port) => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp_relay)
                .map_err(|e| anyhow!("Failed to create SMTP transport: {}", e))?
                .port(port),
        };

        // Same TLS mode as above, with the operator's CA roots added to the default ones.
        if let Some(bundle) = trusted_ca {
            let params = bundle.smtp_tls_parameters(smtp_relay.clone())?;
            builder = builder.tls(match smtp_port {
                None | Some(465) => Tls::Wrapper(params),
                Some(_) => Tls::Required(params),
            });
        }

        let mailer = builder.credentials(creds).build();

        let from = Mailbox::new(
            Some("Scanopy".to_string()),
            smtp_email
                .parse()
                .map_err(|e| anyhow!("Invalid from email address: {}", e))?,
        );

        Ok(Self {
            mailer,
            from,
            relay: smtp_relay,
            port: smtp_port,
        })
    }
}

#[async_trait]
impl EmailTransport for SmtpEmailProvider {
    async fn send(
        &self,
        to: EmailAddress,
        email: &dyn Email,
        base_url: &str,
        self_hosted: bool,
        unsubscribe_url: Option<&str>,
        ses_tags: Option<&str>,
    ) -> Result<(), Error> {
        let to_mbox = Mailbox::new(
            None,
            to.email()
                .parse()
                .map_err(|e| anyhow!("Invalid recipient email address: {}", e))?,
        );

        let body = mime_body(email, base_url, self_hosted)?;

        let builder = lettre::Message::builder()
            .from(self.from.clone())
            .to(to_mbox)
            .subject(email.subject());
        let builder = with_ses_tags(builder, ses_tags);
        let message = with_unsubscribe_headers(builder, unsubscribe_url).multipart(body)?;

        // Log here rather than at the ~8 call sites: they each know *which* email failed
        // but have no idea why, and this is the only point that still holds the reply
        // code and the server's own words. lettre's `Display` carries the enhanced status
        // and its explanation ("535 5.7.139 … basic authentication is disabled"), which is
        // what separates a rejected password from a tenant policy — so it goes out whole
        // rather than being summarised. Deliberately omits the credentials and the body.
        //
        // The error is passed on as itself, not stringified, so `ApiError` can recognise
        // it upstream instead of leaking this text to an end user.
        observe(Dependency::Smtp, self.mailer.send(message))
            .await
            .map_err(|e| {
                // lettre reports a rejected certificate as a connection error, not a TLS one. A
                // rejected certificate also means the relay answered, so the port is not the
                // problem and the implicit-TLS hint would send the operator the wrong way.
                let cert_untrusted = is_untrusted_certificate(&e);
                tracing::error!(
                    relay = %self.relay,
                    port = self.port.unwrap_or(465),
                    smtp_code = e.status().map(u16::from),
                    permanent = e.is_permanent(),
                    transient = e.is_transient(),
                    tls = e.is_tls() || cert_untrusted,
                    timeout = e.is_timeout(),
                    "Failed to send email: {e}.{}{}",
                    implicit_tls_hint(self.port, e.status().is_some() || cert_untrusted),
                    if cert_untrusted {
                        " The relay's certificate is not trusted. If it is signed by a private CA, \
                         set SCANOPY_TRUSTED_CA_BUNDLE to that CA's PEM file."
                    } else {
                        ""
                    }
                );
                Error::new(e)
            })?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::email::messages::EmailCategory;
    use crate::server::metrics::dependency::tests::TestRecorder;
    use crate::server::shared::types::api::ApiError;
    use crate::server::shared::types::error_codes::ErrorCode;

    struct TestEmail;

    impl Email for TestEmail {
        fn delivery(&self) -> crate::server::email::messages::Delivery {
            crate::server::email::messages::Delivery::Immediate
        }

        fn subject(&self) -> String {
            "Reset your password".to_string()
        }

        fn body_html(&self) -> String {
            "<tr><td>Click {base_url}/reset to continue.</td></tr>".to_string()
        }

        fn category(&self) -> EmailCategory {
            EmailCategory::Auth
        }

        fn campaign(&self) -> &'static str {
            "test"
        }
    }

    /// A port with nothing behind it, so a send fails at connect without any network
    /// access or a real mail server.
    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        port
    }

    /// A send failure must reach the API layer as a *typed* lettre error, not as text.
    /// When this was stringified, the mail server's reply — which carries the relay
    /// hostname and the provider's per-request diagnostics — was returned in the response
    /// body and shown to any member in a toast.
    #[tokio::test]
    async fn a_send_failure_reaches_the_client_coded_and_without_the_servers_reply() {
        let relay = "mail.internal.example";
        let provider = SmtpEmailProvider::new(
            "scanopy@example.test".to_string(),
            "hunter2".to_string(),
            "scanopy@example.test".to_string(),
            relay.to_string(),
            Some(closed_port()),
            None,
        )
        .expect("provider should build");

        let recorder = TestRecorder::new();
        let _guard = recorder.install();
        let err = provider
            .send(
                "user@example.test".parse().unwrap(),
                &TestEmail,
                "https://app.example.test",
                true,
                None,
                None,
            )
            .await
            .expect_err("sending to a closed port must fail");

        // Counted, so a relay that stops answering shows up without the logs.
        assert!(recorder.count("smtp", "connect"), "{}", recorder.render());

        // The typed error survives, which is what lets the API layer recognise it.
        assert!(
            err.downcast_ref::<lettre::transport::smtp::Error>()
                .is_some(),
            "the lettre error was flattened into text: {err}"
        );

        let api_error = ApiError::from(err);
        assert!(matches!(
            api_error.error_code,
            Some(ErrorCode::EmailDeliveryFailed)
        ));
        // Nothing about our mail infrastructure goes to the client.
        assert!(
            !api_error.message.contains(relay),
            "the relay host leaked to the client: {}",
            api_error.message
        );
    }

    fn message_with_unsubscribe(url: Option<&str>) -> lettre::Message {
        let builder = lettre::Message::builder()
            .from("Scanopy <scanopy@example.test>".parse().unwrap())
            .to("user@example.test".parse().unwrap())
            .subject("Digest");
        with_unsubscribe_headers(builder, url)
            .body("body".to_string())
            .unwrap()
    }

    /// Tags reach the wire as the header SES reads, and a send without tags
    /// carries none.
    #[test]
    fn ses_tags_are_sent_only_when_given() {
        let message = |tags| {
            let builder = lettre::Message::builder()
                .from("Scanopy <scanopy@example.test>".parse().unwrap())
                .to("user@example.test".parse().unwrap())
                .subject("Notice");
            with_ses_tags(builder, tags)
                .body("body".to_string())
                .unwrap()
        };
        let tags = "category=legal, terms_version=2026-12-01";
        assert_eq!(
            message(Some(tags)).headers().get::<SesMessageTags>(),
            Some(SesMessageTags(tags.to_string()))
        );
        assert_eq!(message(None).headers().get::<SesMessageTags>(), None);
    }

    /// RFC 8058 one-click needs HTTPS. A plain-HTTP self-host still gets a
    /// `List-Unsubscribe` link, which a mail client opens in a browser.
    #[test]
    fn one_click_unsubscribe_is_offered_only_over_https() {
        let https = "https://app.example.test/api/email/unsubscribe/t/discovery_digest";
        let message = message_with_unsubscribe(Some(https));
        assert_eq!(
            message.headers().get::<ListUnsubscribe>(),
            Some(ListUnsubscribe(https.to_string()))
        );
        assert_eq!(
            message.headers().get::<ListUnsubscribePost>(),
            Some(ListUnsubscribePost)
        );

        let http = "http://scanopy.lan:60072/api/email/unsubscribe/t/discovery_digest";
        let message = message_with_unsubscribe(Some(http));
        assert_eq!(
            message.headers().get::<ListUnsubscribe>(),
            Some(ListUnsubscribe(http.to_string()))
        );
        assert_eq!(message.headers().get::<ListUnsubscribePost>(), None);

        let message = message_with_unsubscribe(None);
        assert_eq!(message.headers().get::<ListUnsubscribe>(), None);
        assert_eq!(message.headers().get::<ListUnsubscribePost>(), None);
    }

    /// Mail clients read the URL between the angle brackets of the raw header.
    #[test]
    fn the_unsubscribe_url_reaches_the_wire_intact() {
        let url = "https://app.example.test/api/email/unsubscribe/0b6f/issue_alerts";
        let raw = String::from_utf8(message_with_unsubscribe(Some(url)).formatted()).unwrap();
        assert!(
            raw.contains(&format!("List-Unsubscribe: <{url}>\r\n")),
            "{raw}"
        );
        assert!(
            raw.contains("List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n"),
            "{raw}"
        );
    }

    #[test]
    fn the_implicit_tls_default_is_only_blamed_when_it_could_be_the_cause() {
        // Never reached the server, and on the implicit-TLS default: this is the trap
        // Microsoft 365 self-hosters fall into, so point at 587.
        assert!(implicit_tls_hint(None, false).contains("SCANOPY_SMTP_PORT=587"));
        assert!(implicit_tls_hint(Some(465), false).contains("SCANOPY_SMTP_PORT=587"));

        // Already on a STARTTLS port — suggesting 587 would send them the wrong way.
        assert!(implicit_tls_hint(Some(587), false).is_empty());
        assert!(implicit_tls_hint(Some(25), false).is_empty());

        // The server answered, so the port is fine and the problem is what it said.
        assert!(implicit_tls_hint(None, true).is_empty());
        assert!(implicit_tls_hint(Some(465), true).is_empty());
    }

    /// lettre wraps a rejected relay certificate as a connection error. The send-failure log
    /// relies on `is_untrusted_certificate` still finding it through that wrapping.
    #[tokio::test]
    async fn an_untrusted_relay_certificate_is_recognised_through_lettre() {
        use crate::server::shared::trusted_ca::test_support::serve_test_tls;

        let port = serve_test_tls().await;
        let mailer: AsyncSmtpTransport<Tokio1Executor> =
            AsyncSmtpTransport::<Tokio1Executor>::relay("localhost")
                .unwrap()
                .port(port)
                .build();
        let err = mailer.test_connection().await.unwrap_err();
        assert!(is_untrusted_certificate(&err), "{err}");
    }

    /// An email with inline images goes out as `multipart/related`, and every `cid:` the HTML
    /// references names an image part in the message.
    #[test]
    fn inline_images_travel_in_a_related_part_the_html_resolves() {
        use crate::server::email::messages::{InlineImage, SetupDigest, SetupLine, links};
        use crate::server::shared::types::{Color, Icon};

        let step = |tile| SetupLine {
            name: "Install a daemon",
            description: "Scans your network.",
            action: "Install a daemon",
            link: links::app_path("#daemons"),
            tile,
        };
        let daemon = InlineImage::tile(Icon::SatelliteDish, Color::Green);
        let steps = [step(daemon.clone()), step(daemon)];
        let email = SetupDigest {
            steps: &steps,
            steps_left: 2,
            license_server: false,
        };
        assert_eq!(
            email.body_inline_images().len(),
            1,
            "one part per distinct image"
        );

        let body = mime_body(&email, "https://app.example.test", false).unwrap();
        let message = lettre::Message::builder()
            .from("Scanopy <scanopy@example.test>".parse().unwrap())
            .to("user@example.test".parse().unwrap())
            .subject("Digest")
            .multipart(body)
            .unwrap();
        let raw = String::from_utf8(message.formatted()).unwrap();
        assert!(raw.contains("multipart/related"));

        let html = email.render_html("https://app.example.test", false);
        // The header and footer logos travel as parts too.
        let header = InlineImage::logo(
            crate::server::shared::logos::Logo::Scanopy,
            crate::server::email::logos::LogoSize::Header,
        )
        .unwrap();
        assert!(html.contains(&format!("cid:{}", header.content_id)));
        let cids: Vec<&str> = html
            .split("cid:")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap())
            .collect();
        assert!(!cids.is_empty());
        for cid in cids {
            assert!(
                raw.contains(&format!("Content-ID: <{cid}>")),
                "no part for cid:{cid}"
            );
        }
    }
}

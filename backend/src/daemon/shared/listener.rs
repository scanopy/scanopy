//! The ServerPoll daemon's port, which answers HTTPS and HTTP.
//!
//! The server connects over HTTPS. HTTP stays for the health checks of Docker and the installer on
//! this machine, a reverse proxy in front of the daemon, and self-hosted servers from before the
//! daemon served HTTPS.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::either::Either;

/// How long a new connection may take to send its first byte and finish its TLS handshake.
const OPENING_TIMEOUT: Duration = Duration::from_secs(10);

/// How many connections may be opening at once. Further ones wait in the system's queue.
const MAX_OPENING: usize = 256;

/// The first byte of a TLS connection: a handshake record. No HTTP method starts with it.
const TLS_HANDSHAKE_RECORD: u8 = 0x16;

type Connection = Either<TlsStream<TcpStream>, TcpStream>;

/// Hands axum each connection once it's open. They open apart from each other, so a client that
/// connects and stays silent doesn't hold up the next one.
pub struct HttpsOrHttpListener {
    opened: mpsc::Receiver<(Connection, SocketAddr)>,
    local_addr: SocketAddr,
}

impl HttpsOrHttpListener {
    pub fn new(tcp: TcpListener, tls: rustls::ServerConfig) -> std::io::Result<Self> {
        let local_addr = tcp.local_addr()?;
        let (sender, opened) = mpsc::channel(1);
        tokio::spawn(open_connections(
            tcp,
            TlsAcceptor::from(Arc::new(tls)),
            sender,
        ));
        Ok(Self { opened, local_addr })
    }
}

impl Listener for HttpsOrHttpListener {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.opened.recv().await {
            Some(connection) => connection,
            // The accept loop ends only with the runtime.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(self.local_addr)
    }
}

async fn open_connections(
    mut tcp: TcpListener,
    tls: TlsAcceptor,
    opened: mpsc::Sender<(Connection, SocketAddr)>,
) {
    let slots = Arc::new(Semaphore::new(MAX_OPENING));
    while let Ok(slot) = slots.clone().acquire_owned().await {
        // axum's own accept, which logs and retries an accept error.
        let (stream, address) = Listener::accept(&mut tcp).await;
        let (tls, opened) = (tls.clone(), opened.clone());
        tokio::spawn(async move {
            match timeout(OPENING_TIMEOUT, open(stream, tls)).await {
                Ok(Ok(connection)) => {
                    let _ = opened.send((connection, address)).await;
                }
                Ok(Err(error)) => {
                    tracing::debug!(%address, %error, "A connection ended before it was open")
                }
                Err(_) => tracing::debug!(%address, "A connection took too long to open"),
            }
            drop(slot);
        });
    }
}

async fn open(stream: TcpStream, tls: TlsAcceptor) -> std::io::Result<Connection> {
    let mut first = [0];
    if stream.peek(&mut first).await? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    if first[0] == TLS_HANDSHAKE_RECORD {
        Ok(Either::Left(tls.accept(stream).await?))
    } else {
        Ok(Either::Right(stream))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Router, routing::get};
    use rustls::{CertificateError, ServerConfig, pki_types::pem::PemObject};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::server::daemons::r#impl::tls::DaemonTlsKey;
    use crate::server::shared::outbound::local_client;
    use crate::server::shared::trusted_ca::certificate_error;

    /// A daemon's port, counting the requests that reach it.
    async fn daemon(tls: ServerConfig) -> (u16, Arc<AtomicUsize>) {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = HttpsOrHttpListener::new(tcp, tls).unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        let app = Router::new().route(
            "/",
            get(move || async move {
                counter.fetch_add(1, Ordering::SeqCst);
                "ok"
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await });
        (port, requests)
    }

    async fn request(api_key: &str, port: u16) -> reqwest::Result<reqwest::Response> {
        local_client()
            .use_preconfigured_tls(DaemonTlsKey::from_api_key(api_key).client_config().unwrap())
            .build()
            .unwrap()
            .get(format!("https://127.0.0.1:{port}/"))
            .send()
            .await
    }

    #[tokio::test]
    async fn one_port_answers_https_and_http() {
        let tls = DaemonTlsKey::from_api_key("key").server_config().unwrap();
        let (port, requests) = daemon(tls).await;
        assert!(request("key", port).await.unwrap().status().is_success());
        let http = local_client().build().unwrap();
        let http = http.get(format!("http://127.0.0.1:{port}/")).send().await;
        assert!(http.unwrap().status().is_success());
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn another_key_is_refused_before_a_request_is_sent() {
        let tls = DaemonTlsKey::from_api_key("key").server_config().unwrap();
        let (port, requests) = daemon(tls).await;
        let refused = request("another key", port).await.unwrap_err();
        assert_eq!(
            certificate_error(&refused),
            Some(&CertificateError::ApplicationVerificationFailure)
        );
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_port_without_the_hybrid_key_exchange_is_refused() {
        use crate::server::shared::trusted_ca::test_support::{SELF_SIGNED_CERT, SELF_SIGNED_KEY};
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        let tls =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from_pem_slice(SELF_SIGNED_CERT.as_bytes()).unwrap()],
                    PrivateKeyDer::from_pem_slice(SELF_SIGNED_KEY.as_bytes()).unwrap(),
                )
                .unwrap();
        let (port, requests) = daemon(tls).await;
        let refused = request("key", port).await.unwrap_err();
        // Refused over the key exchange, before the certificate is looked at.
        assert!(certificate_error(&refused).is_none(), "{refused:?}");
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn silent_clients_do_not_hold_up_the_next_one() {
        let tls = DaemonTlsKey::from_api_key("key").server_config().unwrap();
        let (port, _) = daemon(tls).await;
        let mut waiting = Vec::new();
        for first_bytes in [&[][..], &[TLS_HANDSHAKE_RECORD]] {
            let mut stream = tokio::net::TcpSocket::new_v4()
                .unwrap()
                .connect(([127, 0, 0, 1], port).into())
                .await
                .unwrap();
            stream.write_all(first_bytes).await.unwrap();
            waiting.push(stream);
        }
        let answer = timeout(OPENING_TIMEOUT / 2, request("key", port)).await;
        assert!(answer.unwrap().unwrap().status().is_success());
        // They're dropped once their time is up.
        for mut stream in waiting {
            let end = timeout(OPENING_TIMEOUT * 2, stream.read(&mut [0; 64])).await;
            assert!(end.is_ok());
        }
    }
}

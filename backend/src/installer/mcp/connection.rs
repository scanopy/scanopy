//! The Scanopy server this machine's AI clients read, and the key that opens it.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use directories_next::ProjectDirs;
use reqwest::Url;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::certificate::accepting_only;
use crate::installer::server::download::replace_private;
use crate::server::license::service::CLOUD_BASE_URL;
use crate::server::mcp::setup_routes::SetupRoute;
use crate::server::shared::api_key_common::{ApiKeyType, MCP_PATH};
use crate::server::shared::outbound::{is_loopback, local_client};
use crate::server::shared::trusted_ca::certificate_error;

/// The longest a call takes, and the longest a download goes without a byte.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Saved in a file only the user can read.
#[derive(Serialize, Deserialize)]
pub struct Connection {
    pub server_url: Url,
    pub key: String,
    /// The SHA-256 fingerprint of a certificate this computer doesn't trust and the user accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_certificate: Option<String>,
}

impl Connection {
    /// The folder `scanopy mcp` keeps its keys in. Linux names it after the last part only.
    pub fn folder() -> anyhow::Result<PathBuf> {
        let dirs = ProjectDirs::from("com", "scanopy", "scanopy")
            .ok_or_else(|| anyhow!("This user has no home directory to save the key in"))?;
        Ok(dirs.config_dir().to_path_buf())
    }

    fn path() -> anyhow::Result<PathBuf> {
        Ok(Self::folder()?.join("mcp.json"))
    }

    pub fn load() -> anyhow::Result<Self> {
        let path = Self::path()?;
        let text = std::fs::read_to_string(&path).map_err(|e| {
            anyhow!(
                "This computer has no Scanopy key: can't read {} ({e}). Create an MCP key under API Keys in Scanopy and run the command it shows",
                path.display()
            )
        })?;
        let connection: Self = serde_json::from_str(&text)
            .with_context(|| format!("{} is damaged. Create an MCP key under API Keys in Scanopy and run the command it shows", path.display()))?;
        connection.check()?;
        Ok(connection)
    }

    pub fn save(&self) -> anyhow::Result<PathBuf> {
        let path = Self::path()?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)
                .with_context(|| format!("Can't create {}", folder.display()))?;
        }
        replace_private(&path, &serde_json::to_vec_pretty(self)?, None)
            .with_context(|| format!("Can't write {}", path.display()))?;
        Ok(path)
    }

    /// Refuses a key of another type, and an address that isn't a web server's.
    pub fn check(&self) -> anyhow::Result<()> {
        if ApiKeyType::from_key(&self.key) != (ApiKeyType::Mcp, true) {
            bail!(
                "This isn't an MCP key. An MCP key starts with {}. Create one under API Keys in Scanopy.",
                ApiKeyType::Mcp.prefix()
            );
        }
        match self.server_url.scheme() {
            "https" | "http" => Ok(()),
            scheme => bail!("Scanopy servers use https, not {scheme}"),
        }
    }

    /// The server's address as people write it, without a slash at the end.
    pub fn address(&self) -> &str {
        self.server_url.as_str().trim_end_matches('/')
    }

    /// Whether this is Scanopy Cloud, whose certificate is always a public one.
    pub fn is_cloud(&self) -> bool {
        self.server_url.origin() == cloud().origin()
    }

    /// Whether the key crosses a network in the clear.
    pub fn is_unencrypted(&self) -> bool {
        self.server_url.scheme() == "http" && !self.server_url.host_str().is_some_and(is_loopback)
    }

    /// Opens the server for calls, all over one HTTP client.
    pub fn open(self) -> anyhow::Result<Server> {
        let mut http = local_client();
        if let Some(fingerprint) = &self.accepted_certificate {
            http = http.use_preconfigured_tls(accepting_only(fingerprint)?);
        }
        let http = http
            // A redirect could carry the key to an address `check` never saw.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(TIMEOUT)
            .build()?;
        Ok(Server {
            connection: self,
            http,
        })
    }
}

/// The address of Scanopy Cloud.
pub fn cloud() -> Url {
    CLOUD_BASE_URL.parse().expect("CLOUD_BASE_URL is a URL")
}

/// An answer that is not a success: an error, or a redirect.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct ErrorAnswer {
    pub status: reqwest::StatusCode,
    pub message: String,
}

/// The Scanopy server, called with the saved key.
pub struct Server {
    pub connection: Connection,
    http: reqwest::Client,
}

impl Server {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.connection.address())
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
        let server = self.connection.address();
        let response = request
            .bearer_auth(&self.connection.key)
            .send()
            .await
            .map_err(|refused| {
                let changed = self.connection.accepted_certificate.is_some()
                    && certificate_error(&refused).is_some();
                anyhow::Error::new(refused).context(if changed {
                    format!("The certificate of {server} isn't the one you accepted. If it was renewed, run scanopy mcp install to accept the new one")
                } else {
                    format!("Can't reach {server}")
                })
            })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if let Some(target) = response.headers().get("location") {
            let target = String::from_utf8_lossy(target.as_bytes()).into_owned();
            let message = format!(
                "{server} redirects to {target}. Open Scanopy at that address and copy a new command from there."
            );
            bail!(ErrorAnswer { status, message });
        }
        // A value in the address that can't be read is refused in plain text.
        let is_text = response
            .headers()
            .get("content-type")
            .is_some_and(|value| value.as_bytes().starts_with(b"text/plain"));
        let text = response.text().await.unwrap_or_default();
        let body: Value = serde_json::from_str(&text).unwrap_or_default();
        let message = match body["error"].as_str() {
            // An unfinished payment names the page where the user finishes it.
            Some(error) => match body["params"]["url"].as_str() {
                Some(url) => format!("{server} answered {status}: {error} {url}"),
                None => format!("{server} answered {status}: {error}"),
            },
            None if is_text && !text.trim().is_empty() => {
                format!("{server} answered {status}: {}", text.trim())
            }
            None => format!("{server} answered {status}"),
        };
        bail!(ErrorAnswer { status, message });
    }

    /// Calls one MCP method on the server. `/mcp` keeps no session, so each call stands alone.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: impl Serialize,
    ) -> anyhow::Result<T> {
        let request = self
            .http
            .post(self.url(MCP_PATH))
            .timeout(TIMEOUT)
            .header("accept", "application/json, text/event-stream")
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }));
        let mut body: Value = self.send(request).await?.json().await?;
        if let Some(message) = body["error"]["message"].as_str() {
            bail!("{message}");
        }
        Ok(serde_json::from_value(body["result"].take())?)
    }

    /// Calls one REST route for a setup tool and returns the answer's `data`.
    pub async fn api<T: DeserializeOwned>(
        &self,
        route: SetupRoute,
        id: Option<uuid::Uuid>,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> anyhow::Result<T> {
        let mut request = self
            .http
            .request(route.method(), self.url(&route.path(id)))
            .timeout(TIMEOUT)
            .query(query);
        if let Some(body) = body {
            request = request.json(body);
        }
        let mut answer: Value = self.send(request).await?.json().await?;
        serde_json::from_value(answer["data"].take())
            .context("This version of scanopy can't read the server's answer. Upgrade scanopy")
    }

    /// Downloads an export. `path` is what the server's `scanopy_export` answered with.
    pub async fn download(&self, path: &str) -> anyhow::Result<reqwest::Response> {
        if !path.starts_with("/api/v1/") {
            bail!("The server named an export outside its API");
        }
        self.send(self.http.get(self.url(path))).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(server_url: &str, key: &str) -> Connection {
        Connection {
            server_url: server_url.parse().unwrap(),
            key: key.to_string(),
            accepted_certificate: None,
        }
    }

    #[test]
    fn only_an_mcp_key_is_accepted() {
        assert!(
            connection("https://scanopy.example", "scp_m_x")
                .check()
                .is_ok()
        );
        assert!(
            connection("https://scanopy.example", "scp_u_x")
                .check()
                .is_err()
        );
        assert!(connection("https://scanopy.example", "x").check().is_err());
        assert!(
            connection("ftp://scanopy.example", "scp_m_x")
                .check()
                .is_err()
        );

        let is_unencrypted = |url| connection(url, "scp_m_x").is_unencrypted();
        assert!(is_unencrypted("http://scanopy.example"));
        assert!(!is_unencrypted("https://scanopy.example"));
        assert!(!is_unencrypted("http://localhost:60072"));

        let is_cloud = |url: &str| connection(url, "scp_m_x").is_cloud();
        assert!(is_cloud(CLOUD_BASE_URL));
        assert!(is_cloud(&format!("{CLOUD_BASE_URL}/")));
        assert!(!is_cloud("https://scanopy.example"));
    }
}

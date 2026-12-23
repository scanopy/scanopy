//! The Scanopy server this machine's AI clients read, and the key that opens it.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use directories_next::ProjectDirs;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::installer::server::download::replace_private;
use crate::server::mcp::setup_routes::SetupRoute;
use crate::server::shared::api_key_common::{ApiKeyType, MCP_PATH};
use crate::server::shared::outbound::local_client;

const TIMEOUT: Duration = Duration::from_secs(120);

/// Saved in a file only the user can read.
#[derive(Serialize, Deserialize)]
pub struct Connection {
    pub server_url: String,
    pub key: String,
    #[serde(default)]
    pub allow_insecure_http: bool,
    #[serde(default)]
    pub allow_self_signed_certs: bool,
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
                "Can't read {} ({e}). Run: scanopy mcp install --key-file <file holding an MCP key>",
                path.display()
            )
        })?;
        let connection: Self = serde_json::from_str(&text)
            .with_context(|| format!("{} is damaged. Run scanopy mcp install", path.display()))?;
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

    /// Refuses a key of another type, and a server that would get the key unencrypted.
    pub fn check(&self) -> anyhow::Result<()> {
        if ApiKeyType::from_key(&self.key) != (ApiKeyType::Mcp, true) {
            bail!(
                "This isn't an MCP key. An MCP key starts with {}. Create one under API Keys in Scanopy.",
                ApiKeyType::Mcp.prefix()
            );
        }
        let url = reqwest::Url::parse(&self.server_url)
            .with_context(|| format!("{} isn't a URL", self.server_url))?;
        match url.scheme() {
            "https" => Ok(()),
            "http" if self.allow_insecure_http => Ok(()),
            "http" => bail!(
                "{} sends your key unencrypted. Use https, or add --allow-insecure-http on a network you trust.",
                self.server_url
            ),
            scheme => bail!("Scanopy servers use https, not {scheme}"),
        }
    }

    /// Opens the server for calls, all over one HTTP client.
    pub fn open(self) -> anyhow::Result<Server> {
        let http = local_client()
            .danger_accept_invalid_certs(self.allow_self_signed_certs)
            // A redirect could carry the key to an address `check` never saw.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .build()?;
        Ok(Server {
            connection: self,
            http,
        })
    }
}

/// The Scanopy server, called with the saved key.
pub struct Server {
    pub connection: Connection,
    http: reqwest::Client,
}

impl Server {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.connection.server_url.trim_end_matches('/'))
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
        let server = &self.connection.server_url;
        let response = request
            .bearer_auth(&self.connection.key)
            .send()
            .await
            .with_context(|| format!("Can't reach {server}"))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if let Some(target) = response.headers().get("location") {
            let target = String::from_utf8_lossy(target.as_bytes()).into_owned();
            bail!(
                "{server} redirects to {target}. Install again with --server-url set to the address it redirects to."
            );
        }
        let body: Value = response.json().await.unwrap_or_default();
        match body["error"].as_str() {
            // An unfinished payment names the page where the user finishes it.
            Some(error) => match body["params"]["url"].as_str() {
                Some(url) => bail!("{server} answered {status}: {error} {url}"),
                None => bail!("{server} answered {status}: {error}"),
            },
            None => bail!("{server} answered {status}"),
        }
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
            server_url: server_url.to_string(),
            key: key.to_string(),
            allow_insecure_http: false,
            allow_self_signed_certs: false,
        }
    }

    #[test]
    fn only_an_mcp_key_over_https_is_accepted() {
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

        let mut plain = connection("http://scanopy.example", "scp_m_x");
        assert!(plain.check().is_err());
        plain.allow_insecure_http = true;
        assert!(plain.check().is_ok());
    }
}

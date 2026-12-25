//! Serves MCP on stdin and stdout. Nothing else may print to stdout here: the client reads it as
//! protocol.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, anyhow};
use directories_next::UserDirs;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext},
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
};
use serde_json::{Value, json};

use super::connection::{Connection, Server};
use super::fix::{self, Fixes};
use super::setup;
use crate::server::mcp::tools::{EXPORT_TOOL, INSTRUCTIONS};

pub async fn run() -> anyhow::Result<()> {
    let server = Arc::new(Connection::load()?.open()?);
    setup::key_file::clean_up();
    eprintln!("scanopy mcp reads {}", server.connection.address());
    let service = Proxy::new(server)
        .serve(rmcp::transport::io::stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}

/// Answers the setup and fix tools here, and forwards every other tool to the server.
pub struct Proxy {
    pub(super) server: Arc<Server>,
    pub(super) fixes: Fixes,
    own_tools: ToolRouter<Self>,
}

impl ServerHandler for Proxy {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("scanopy", env!("CARGO_PKG_VERSION")))
            .with_instructions(format!(
                "{INSTRUCTIONS}{}{}",
                setup::INSTRUCTIONS,
                fix::INSTRUCTIONS
            ))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut list: ListToolsResult = self
            .server
            .call("tools/list", json!({}))
            .await
            .map_err(|e| ErrorData::internal_error(format!("{e:#}"), None))?;
        list.tools.extend(self.own_tools.list_all());
        Ok(list)
    }

    /// A failed call is a tool error, which the agent can read and act on.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if self.own_tools.has_route(&request.name) {
            let call = ToolCallContext::new(self, request, context);
            return self.own_tools.call(call).await;
        }
        let result = self
            .forward(request)
            .await
            .unwrap_or_else(|e| CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]));
        Ok(result.into())
    }
}

impl Proxy {
    pub(super) fn new(server: Arc<Server>) -> Self {
        Self {
            server,
            fixes: Fixes::default(),
            own_tools: Self::setup_tools() + Self::fix_tools(),
        }
    }

    async fn forward(&self, request: CallToolRequestParams) -> anyhow::Result<CallToolResult> {
        let is_export = request.name == EXPORT_TOOL;
        let params = json!({ "name": request.name, "arguments": request.arguments });
        let result: Value = self.server.call("tools/call", params).await?;
        if is_export && result["isError"] != json!(true) {
            let saved = self.save_export(&result).await?;
            let answer = json!({ "saved_to": saved });
            return Ok(CallToolResult::success(vec![ContentBlock::text(
                answer.to_string(),
            )]));
        }
        Ok(serde_json::from_value(result)?)
    }

    /// Saves the export the server named in the user's Downloads folder.
    async fn save_export(&self, result: &Value) -> anyhow::Result<PathBuf> {
        let answer: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or_default())?;
        let path = answer["path"]
            .as_str()
            .ok_or_else(|| anyhow!("The server named no export"))?;
        let mut response = self.server.download(path).await?;

        let dirs = UserDirs::new().ok_or_else(|| anyhow!("This user has no home directory"))?;
        let folder = export_folder(dirs.download_dir(), dirs.home_dir());
        let file = folder.join(file_name(path, chrono::Local::now()));
        write_body(&file, &mut response).await?;
        Ok(file)
    }
}

/// The home folder stands in for a Downloads folder that isn't there, as on a server without a
/// desktop.
fn export_folder<'a>(downloads: Option<&'a Path>, home: &'a Path) -> &'a Path {
    downloads.filter(|folder| folder.is_dir()).unwrap_or(home)
}

/// Writes the whole body to a new file. A download that breaks off leaves no file, so a partial
/// export never passes for a whole one.
async fn write_body(file: &Path, response: &mut reqwest::Response) -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    let cant_write = || format!("Can't write {}", file.display());
    let mut out = tokio::fs::File::create_new(file)
        .await
        .with_context(cant_write)?;
    let copied = async {
        while let Some(chunk) = response
            .chunk()
            .await
            .context("The download broke off. Run the export again")?
        {
            out.write_all(&chunk).await.with_context(cant_write)?;
        }
        out.flush().await.with_context(cant_write)
    }
    .await;
    if copied.is_err() {
        drop(out);
        let _ = tokio::fs::remove_file(file).await;
    }
    copied
}

/// `/api/v1/hosts/export/csv?…` becomes `scanopy-hosts-20261222-140500-123.csv`. Only letters,
/// digits and dashes are kept, so a server can't place the file elsewhere.
fn file_name(path: &str, at: chrono::DateTime<chrono::Local>) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect()
    };
    let route = path.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = route.trim_start_matches("/api/v1/").split('/').collect();
    format!(
        "scanopy-{}-{}.{}",
        clean(segments.first().copied().unwrap_or_default()),
        at.format("%Y%m%d-%H%M%S-%3f"),
        clean(segments.last().copied().unwrap_or_default()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_goes_home_without_a_downloads_folder() {
        let home = tempfile::tempdir().unwrap();
        let downloads = home.path().join("Downloads");
        assert_eq!(export_folder(Some(&downloads), home.path()), home.path());
        std::fs::create_dir(&downloads).unwrap();
        assert_eq!(export_folder(Some(&downloads), home.path()), downloads);
    }

    /// The server promises 100 bytes, sends 4 and hangs up.
    #[tokio::test]
    async fn a_download_that_breaks_off_leaves_no_file() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 1024]).await;
            let part = "HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\npart";
            socket.write_all(part.as_bytes()).await.unwrap();
        });
        let client = crate::server::shared::outbound::local_client();
        let mut response = client.build().unwrap().get(url).send().await.unwrap();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("export.csv");
        assert!(write_body(&file, &mut response).await.is_err());
        assert!(!file.exists());
    }

    #[test]
    fn an_export_is_always_one_file_in_the_folder() {
        for path in [
            "/api/v1/hosts/export/csv?site_ids=1/2",
            "/api/v1/../../etc/export/csv",
            "/api/v1/..%2f/export/..",
        ] {
            let name = file_name(path, chrono::Local::now());
            assert_eq!(Path::new(&name).components().count(), 1, "{name}");
            assert!(name.starts_with("scanopy-"), "{name}");
        }
    }
}

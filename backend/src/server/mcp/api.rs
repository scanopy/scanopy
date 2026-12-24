//! Reads through the app's own router, as the caller.

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Request, Response, StatusCode, header::CONTENT_TYPE, request::Parts},
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tower::Service;
use url::form_urlencoded;

use crate::server::{
    auth::middleware::{auth::AuthenticatedEntity, rate_limit::count_request},
    shared::entities::EntityDiscriminants,
};

/// The most a single internal response may hold. A CSV of a large switch's ports is about 100 KB.
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// One page of a list endpoint.
pub struct Page {
    pub records: Vec<Value>,
    pub total: u64,
}

/// The REST API as one caller sees it.
pub struct Api {
    router: Router,
    caller: AuthenticatedEntity,
}

impl Api {
    /// `parts`: the MCP request, whose extensions hold the identity the auth extractor resolved.
    pub fn new(router: Router, parts: &Parts) -> Result<Self, String> {
        let caller = parts
            .extensions
            .get::<AuthenticatedEntity>()
            .cloned()
            .ok_or("Not authenticated")?;
        Ok(Self { router, caller })
    }

    /// GET `path`. Each call counts toward the caller's rate limit, as it would over HTTP.
    async fn send(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> Result<Response<Bytes>, String> {
        count_request(&self.caller).map_err(|e| e.message)?;
        let query = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query)
            .finish();
        let mut request = Request::get(format!("{path}?{query}"))
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        // The extractor reads a cached identity before it reads any header. Extensions can't
        // arrive over the network, so only this module can set one.
        request.extensions_mut().insert(self.caller.clone());

        let response = match self.router.clone().call(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        };
        let (head, body) = response.into_parts();
        let body = to_bytes(body, MAX_BODY_BYTES)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Response::from_parts(head, body))
    }

    async fn json(&self, path: &str, query: &[(String, String)]) -> Result<Value, String> {
        let response = self.send(path, query).await?;
        if !response.status().is_success() {
            return Err(refusal(&response));
        }
        serde_json::from_slice(response.body()).map_err(|e| e.to_string())
    }

    /// One page of a list endpoint.
    pub async fn list(&self, path: &str, query: &[(String, String)]) -> Result<Page, String> {
        let mut value = self.json(path, query).await?;
        let Value::Array(records) = value["data"].take() else {
            return Err(format!("The answer of {path} is not a list"));
        };
        let total = value["meta"]["pagination"]["total_count"]
            .as_u64()
            .unwrap_or(records.len() as u64);
        Ok(Page { records, total })
    }

    /// One record by id. A record on a site the caller can't see gets the same answer as an id
    /// that doesn't exist.
    pub async fn get(
        &self,
        entity: EntityDiscriminants,
        list_path: &str,
        id: uuid::Uuid,
    ) -> Result<Value, String> {
        let response = self.send(&format!("{list_path}/{id}"), &[]).await?;
        match response.status() {
            status if status.is_success() => {
                let mut value: Value =
                    serde_json::from_slice(response.body()).map_err(|e| e.to_string())?;
                Ok(value["data"].take())
            }
            StatusCode::NOT_FOUND | StatusCode::FORBIDDEN => Err(format!(
                "No {} with id {id}, or this key can't see it",
                <&str>::from(entity)
            )),
            _ => Err(refusal(&response)),
        }
    }

    /// The rows of an entity's CSV export, read into the columns `T` names.
    pub async fn csv<T: DeserializeOwned>(
        &self,
        list_path: &str,
        query: &[(String, String)],
    ) -> Result<Vec<T>, String> {
        let response = self.send(&format!("{list_path}/export/csv"), query).await?;
        if !response.status().is_success() {
            return Err(refusal(&response));
        }
        csv::Reader::from_reader(response.body().as_ref())
            .deserialize()
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }
}

/// Why a request failed, in the REST API's own words when it gave any.
fn refusal(response: &Response<Bytes>) -> String {
    error_text(response.headers(), response.body())
        .unwrap_or_else(|| format!("The server answered {}", response.status()))
}

/// The REST API's words for a failed request. Axum refuses a value in the path or the query that
/// can't be read in plain text, and everything else is JSON.
pub fn error_text(headers: &HeaderMap, body: &[u8]) -> Option<String> {
    let is_text = headers
        .get(CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/plain"));
    let text = if is_text {
        String::from_utf8_lossy(body).trim().to_string()
    } else {
        let body: Value = serde_json::from_slice(body).ok()?;
        body["error"].as_str()?.to_string()
    };
    (!text.is_empty()).then_some(text)
}

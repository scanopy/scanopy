//! Reads through the app's own router, as the caller.

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, request::Parts},
};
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
    ) -> Result<(StatusCode, Vec<u8>), String> {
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
        let status = response.status();
        let body = to_bytes(response.into_body(), MAX_BODY_BYTES)
            .await
            .map_err(|e| e.to_string())?;
        Ok((status, body.to_vec()))
    }

    async fn json(&self, path: &str, query: &[(String, String)]) -> Result<Value, String> {
        let (status, body) = self.send(path, query).await?;
        if !status.is_success() {
            return Err(refusal(status, &body));
        }
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }

    /// One page of a list endpoint.
    pub async fn list(&self, path: &str, query: &[(String, String)]) -> Result<Page, String> {
        let mut value = self.json(path, query).await?;
        let records = match value["data"].take() {
            Value::Array(records) => records,
            _ => Vec::new(),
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
        let (status, body) = self.send(&format!("{list_path}/{id}"), &[]).await?;
        match status {
            status if status.is_success() => {
                let mut value: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
                Ok(value["data"].take())
            }
            StatusCode::NOT_FOUND | StatusCode::FORBIDDEN => Err(format!(
                "No {} with id {id}, or this key can't see it",
                <&str>::from(entity)
            )),
            status => Err(refusal(status, &body)),
        }
    }

    /// An entity's CSV export, each row keyed by column.
    pub async fn csv(
        &self,
        list_path: &str,
        query: &[(String, String)],
    ) -> Result<Vec<Value>, String> {
        let (status, body) = self.send(&format!("{list_path}/export/csv"), query).await?;
        if !status.is_success() {
            return Err(refusal(status, &body));
        }
        csv::Reader::from_reader(body.as_slice())
            .deserialize::<std::collections::BTreeMap<String, String>>()
            .map(|row| {
                row.map(|row| {
                    row.into_iter()
                        .filter(|(_, value)| !value.is_empty())
                        .map(|(column, value)| (column, Value::String(value)))
                        .collect()
                })
                .map_err(|e| e.to_string())
            })
            .collect()
    }
}

/// Why a request failed, in the REST API's own words when it gave any.
fn refusal(status: StatusCode, body: &[u8]) -> String {
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    match body["error"].as_str() {
        Some(error) => error.to_string(),
        None => format!("The server answered {status}"),
    }
}

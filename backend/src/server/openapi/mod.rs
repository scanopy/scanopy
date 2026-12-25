//! OpenAPI spec generation
//!
//! Uses utoipa-axum for automatic route documentation.
//! Routes and schemas are collected automatically from handlers via OpenApiRouter.
//!
//! Endpoints tagged with "internal" are included in the full spec (for client generation)
//! but filtered out of the public spec.

use serde_json::json;
use utoipa::OpenApi as OpenApiDerive;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::Schema;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::openapi::{Components, OpenApi, PathItem};

use crate::daemon::discovery::types::warnings::SnmpCheck;
use crate::server::auth::access::DisplayAction;
use crate::server::auth::middleware::billing::LicenseHomeTab;
use crate::server::bindings::r#impl::base::Binding;
use crate::server::credentials::handlers::CredentialOrderField;
use crate::server::credentials::r#impl::base::Credential;
use crate::server::credentials::r#impl::types::{
    CredentialIntegration, CredentialOsFields, CredentialRole, CredentialTypeDiscriminants,
    OsFamily, Target, UpstreamSupport,
};
use crate::server::daemon_api_keys::handlers::DaemonApiKeyOrderField;
use crate::server::daemon_api_keys::r#impl::base::DaemonApiKey;
use crate::server::daemons::handlers::DaemonOrderField;
use crate::server::daemons::r#impl::base::Daemon;
use crate::server::daemons::r#impl::install_artifacts::InstallCommandType;
use crate::server::dependencies::handlers::DependencyOrderField;
use crate::server::dependencies::r#impl::base::Dependency;
use crate::server::discovery::handlers::DiscoveryOrderField;
use crate::server::discovery::r#impl::base::Discovery;
use crate::server::hosts::handlers::HostOrderField;
use crate::server::hosts::r#impl::base::Host;
use crate::server::hosts::r#impl::virtualization::HostVirtualizationState;
use crate::server::interfaces::r#impl::base::Interface;
use crate::server::invites::r#impl::base::Invite;
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::issues::types::{
    IssueAction, IssueCategory, IssueFix, IssueOrderField, IssuePriority,
};
use crate::server::live_updates::types::{
    LiveDaemonUpdate, LiveServerUpdate, LiveTopologyUpdate, LiveUpdate,
};
use crate::server::organizations::r#impl::base::Organization;
use crate::server::ports::r#impl::base::Port;
use crate::server::servers::r#impl::base::Server;
use crate::server::services::handlers::ServiceOrderField;
use crate::server::services::r#impl::base::Service;
use crate::server::shared::handlers::query::{OrderDirection, PaginationParams};
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::Stability;
use crate::server::shared::types::entities::{EntityFreshness, EntitySourceDiscriminants};
use crate::server::shared::types::entity_field::{
    EntityField, FieldFormat, FieldGroup, Hop, MetadataFixture,
};
use crate::server::shared::types::field_definition::{
    FieldDefinition, FieldType, InlineFormat, SelectOption,
};
use crate::server::shares::r#impl::base::Share;
use crate::server::sites::handlers::SiteOrderField;
use crate::server::sites::r#impl::Site;
use crate::server::snapshots::types::base::Snapshot;
use crate::server::subnets::handlers::SubnetOrderField;
use crate::server::subnets::r#impl::base::Subnet;
use crate::server::subnets::r#impl::nesting::SubnetResponse;
use crate::server::tags::groups::base::TagGroup;
use crate::server::tags::groups::handlers::TagGroupOrderField;
use crate::server::tags::handlers::TagOrderField;
use crate::server::tags::r#impl::base::Tag;
use crate::server::topology::types::base::Topology;
use crate::server::topology::types::views::{
    DependencyMemberType, InspectorSection, ViewElementConfig, ViewElementOrder,
    ViewHandleStrategy, ViewInspectorConfig, ViewLayoutAlgorithm, ViewLayoutConfig, ViewRootOrder,
};
use crate::server::user_api_keys::handlers::UserApiKeyOrderField;
use crate::server::users::r#impl::base::User;
use crate::server::users::members::{MemberOrderField, MemberStatus};
use crate::server::vlans::handlers::VlanOrderField;
use crate::server::vlans::r#impl::base::Vlan;

/// OpenAPI tags that aren't derived from an `Entity`.
///
/// Entity endpoints tag themselves with `T::ENTITY_NAME_PLURAL` so the tag and the
/// entity can never drift. These are the rest. They live here as constants for the
/// same reason: a literal at the call site is how `"daemons"` and `"hosts"` ended up
/// as separate, undeclared tags alongside `Daemons` and `Hosts`.
pub mod tags {
    /// Hidden from the public spec, kept in the full one for client generation.
    pub const INTERNAL: &str = "internal";
    /// Search across every entity type.
    pub const SEARCH: &str = "Search";
    /// Version and compatibility checking.
    pub const SYSTEM: &str = "System";
}

/// Tag used to mark endpoints that should be hidden from public documentation
/// but included in the full OpenAPI spec for client generation.
const INTERNAL_TAG: &str = tags::INTERNAL;
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// OpenAPI base configuration
///
/// Paths, schemas, and tags are collected automatically from handler annotations by utoipa-axum.
/// Only API metadata and security schemes need to be defined here.
#[derive(OpenApiDerive)]
#[openapi(
    components(schemas(
        PaginationParams,
        OrderDirection,
        HostOrderField,
        ServiceOrderField,
        TagOrderField,
        DependencyOrderField,
        SubnetOrderField,
        DaemonOrderField,
        CredentialOrderField,
        DiscoveryOrderField,
        VlanOrderField,
        UserApiKeyOrderField,
        DaemonApiKeyOrderField,
        crate::server::servers::handlers::ServerOrderField,
        // A row of the servers list. The paged list response names it inline, so it is listed here.
        crate::server::servers::handlers::ServerSummary,
        SiteOrderField,
        TagGroupOrderField,
        MemberOrderField,
        MemberStatus,
        IssueOrderField,
        IssueCategory,
        IssuePriority,
        // The targets an install stage passes through, which the stage fixture lists. No API field
        // carries it.
        crate::installer::report::InstallTarget,
        // Derived staleness status. Not a field on any entity (it's computed
        // per-request against the site's window), so nothing else pulls it
        // into the schema — but the frontend must derive its union from here
        // rather than hand-maintaining one.
        EntityFreshness,
        // What a role holds on a resource. Travels inside the resources fixture's untyped
        // `TypeMetadata.metadata`, so nothing else pulls it into the schema.
        DisplayAction,
        // What clears an Issue. Travels inside the issue types', daemon healths' and terminal
        // reasons' untyped `TypeMetadata.metadata` (`fix`, `issue_fix`), so nothing else pulls it
        // into the schema; the Issues list dispatches on `IssueAction`'s `type` from here.
        IssueFix,
        IssueAction,
        // A view's element hierarchy, filters and element marks. Travels inside the views fixture's
        // untyped `TypeMetadata.metadata`, so nothing else pulls it into the schema; the topology
        // types its colour marks and filters from here.
        ViewElementConfig,
        // The live-update stream's events. Its SSE route sits outside the spec, so nothing else
        // pulls them in; the app types the stream from here.
        LiveUpdate,
        LiveTopologyUpdate,
        LiveDaemonUpdate,
        LiveServerUpdate,
        // A view's inspector sections and dependency creation mode, from the same fixture; the
        // inspector types its section registry from here rather than keeping its own union.
        ViewInspectorConfig,
        InspectorSection,
        DependencyMemberType,
        // A view's layout choices, from the same fixture; the topology layout pipeline reads
        // these instead of branching on view ids.
        ViewLayoutConfig,
        ViewLayoutAlgorithm,
        ViewHandleStrategy,
        ViewElementOrder,
        ViewRootOrder,
        // The filter state a host virtualization type files under. Travels inside
        // `host-virtualizations.json`'s untyped `TypeMetadata.metadata`.
        HostVirtualizationState,
        // Release maturity of credential types and features. Travels to the frontend inside
        // the untyped `TypeMetadata.metadata` blob, so nothing else pulls it into the schema — but the
        // frontend must derive its union from here rather than hand-maintaining one.
        Stability,
        // Whether the vendor publishes the API a credential type talks to. Travels the same way
        // `Stability` does and for the same reason — and it is a *separate* axis: an
        // integration can be `Stable` and still ride an undocumented endpoint, as UniFi is.
        UpstreamSupport,
        // Whether a credential type is a login other credentials use. Travels like `Stability`; the
        // form and the pickers type it from here.
        CredentialRole,
        // The integration a credential type belongs to. Travels inside `TypeMetadata.metadata` like
        // `Stability`, and keys `credential-integrations.json`; the picker types its
        // grouping key from here.
        CredentialIntegration,
        // The tabs a license-plan org opens on Scanopy Cloud. Travels inside the billing plans
        // fixture's untyped `TypeMetadata.metadata`; the sidebar types its tab list from here.
        LicenseHomeTab,
        // Which credential fields depend on which declared OS. Travels inside `TypeMetadata.metadata`
        // like `CredentialIntegration`; the form types its picker placement from here.
        CredentialOsFields,
        // The troubleshooting checklists. Travel inside `troubleshooting-checks.json`'s untyped
        // `TypeMetadata.metadata`; both checklists type their rows and slots from here.
        crate::installer::checks::TroubleshootingCheck,
        crate::installer::checks::CheckStep,
        crate::installer::checks::CheckError,
        crate::installer::checks::CheckSlot,
        // The links in `license-problems.json`'s descriptions, which the app fills by name.
        crate::server::license::problem::LicenseProblemSlot,
        // How an operator checks a scan warning against the device. Travels inside the warning
        // codes fixture's untyped `TypeMetadata.metadata`; the warning report types its command
        // builder from here.
        SnmpCheck,
        // Each OS's oldest supported release. Travels in `daemon-os.json`'s untyped
        // `TypeMetadata.metadata`; the install wizard types its floor line from here.
        crate::server::daemons::r#impl::base::MinimumOsVersion,
        // Referenced by the install-command query parameter, so it needs a registered schema.
        InstallCommandType,
        // The subnet list and get-by-id body. Inlined into the generic envelopes, so registered by
        // name for the frontend to type its rows from.
        SubnetResponse,
        // Referenced by the credential-list `?type` filter, which utoipa collects from
        // `IntoParams` without registering the schema it points at.
        CredentialTypeDiscriminants,
        // Referenced by the host-list `?sources` filter, for the same reason.
        EntitySourceDiscriminants,
        // Referenced by the credential-list `?targets` and `?daemon_os` filters, for the same reason.
        Target,
        OsFamily,
        // Dynamic form metadata. Travels to the frontend inside the untyped `TypeMetadata.metadata`
        // blob and the scan-settings fixture, so nothing else pulls it into the schema — but the
        // frontend must derive its `field_type` union from here rather than hand-maintaining one.
        // Hand-maintaining it is what let the credential form guess "is this a port?" from a label.
        // The entity field registry, carried in the entities and edge-types fixtures for the same
        // reason.
        EntityField,
        Hop,
        FieldFormat,
        MetadataFixture,
        FieldGroup,
        FieldDefinition,
        FieldType,
        SelectOption,
        InlineFormat
    )),
    info(
        title = "Scanopy API",
        version = "1",
        description = r#"
Site topology discovery and visualization API.

## Authentication

Two authentication methods are supported:

| Method | Header | Use Case |
|--------|--------|----------|
| User API key | `Authorization: Bearer scp_u_...` | Programmatic access, integrations |
| Session cookie | `Cookie: session_id=...` | Web UI (via `/api/auth/login`) |

User API keys require your organization to have API access enabled. Create keys at **Platform > API Keys**.

## Rate Limiting

Limit: 300 requests/minute

Burst: 150

Response headers: `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`

When rate limited, you'll receive HTTP `429 Too Many Requests` with a `Retry-After` header.

## Pagination

List endpoints support pagination via query parameters:

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `limit` | integer | 50 | Maximum results to return (1-1000). Use 0 for no limit. |
| `offset` | integer | 0 | Number of results to skip |

Example: `GET /api/v1/hosts?limit=10&offset=20`

## Response Format

All responses use a standard envelope:

```json
{
  "success": true,
  "data": { ... },
  "meta": {
    "api_version": 1,
    "server_version": "{{SERVER_VERSION}}"
  }
}
```

**Paginated list responses** include pagination metadata:

```json
{
  "success": true,
  "data": [ ... ],
  "meta": {
    "api_version": 1,
    "server_version": "{{SERVER_VERSION}}",
    "pagination": {
      "total_count": 142,
      "limit": 50,
      "offset": 0,
      "has_more": true
    }
  }
}
```

| Field | Description |
|-------|-------------|
| `total_count` | Total items matching your query (ignoring pagination) |
| `limit` | Applied limit (your request or default) |
| `offset` | Applied offset |
| `has_more` | `true` if more results exist beyond this page |

**Error responses** include an `error` field instead of `data`:

```json
{
  "success": false,
  "error": "Resource not found",
  "meta": { ... }
}
```

**Common status codes:** `400` validation error, `401` unauthorized, `403` forbidden, `404` not found, `409` conflict, `429` rate limited.

## Versioning

Endpoints are prefixed with `/api/v1/`. The API version is an integer (`api_version: 1`) returned in every response, versioned independently from the application. Check `GET /api/version` for current versions.

**While Scanopy is pre-v1.0 (current: {{SERVER_VERSION}})**, the API should be considered unstable. Breaking changes may be introduced in any release without incrementing the API version. We recommend pinning to a specific Scanopy release if you depend on API stability, and reviewing the [changelog](https://scanopy.net/changelog) before upgrading. After Scanopy reaches v1.0, breaking API changes will only occur with an API version increment.

## Multi-Tenancy

Resources are scoped to your **organization** and **site(s)**:

- You can only access entities within your organization
- Site-level entities (hosts, services, etc.) are filtered to sites you have access to
- Use `?site_id=<UUID>` to filter list endpoints to a specific site
- API keys can be scoped to a subset of your accessible sites
"#,
        license(name = "Dual (AGPL3.0, Commercial License Available)")
    ),
    // Documentation renderers build their request examples from these. Without them
    // they fall back to a placeholder host, which also breaks static-render hydration.
    servers(
        (url = "https://app.scanopy.net", description = "Scanopy Cloud"),
        (
            url = "{scheme}://{host}",
            description = "Self-hosted server",
            variables(
                ("scheme" = (default = "https", enum_values("https", "http"))),
                ("host" = (default = "scanopy.example.com", description = "Host and optional port of your Scanopy server"))
            )
        )
    ),
    tags(
        // Entity tags - descriptions sourced from Entity trait for consistency
        (name = Binding::ENTITY_NAME_PLURAL, description = Binding::ENTITY_DESCRIPTION),
        (name = Daemon::ENTITY_NAME_PLURAL, description = Daemon::ENTITY_DESCRIPTION),
        (name = DaemonApiKey::ENTITY_NAME_PLURAL, description = DaemonApiKey::ENTITY_DESCRIPTION),
        (name = Discovery::ENTITY_NAME_PLURAL, description = Discovery::ENTITY_DESCRIPTION),
        (name = Dependency::ENTITY_NAME_PLURAL, description = Dependency::ENTITY_DESCRIPTION),
        (name = Host::ENTITY_NAME_PLURAL, description = Host::ENTITY_DESCRIPTION),
        (name = Interface::ENTITY_NAME_PLURAL, description = Interface::ENTITY_DESCRIPTION),
        (name = IPAddress::ENTITY_NAME_PLURAL, description = IPAddress::ENTITY_DESCRIPTION),
        (name = Invite::ENTITY_NAME_PLURAL, description = Invite::ENTITY_DESCRIPTION),
        (name = Site::ENTITY_NAME_PLURAL, description = Site::ENTITY_DESCRIPTION),
        (name = Organization::ENTITY_NAME_PLURAL, description = Organization::ENTITY_DESCRIPTION),
        (name = Port::ENTITY_NAME_PLURAL, description = Port::ENTITY_DESCRIPTION),
        (name = Server::ENTITY_NAME_PLURAL, description = Server::ENTITY_DESCRIPTION),
        (name = Service::ENTITY_NAME_PLURAL, description = Service::ENTITY_DESCRIPTION),
        (name = Share::ENTITY_NAME_PLURAL, description = Share::ENTITY_DESCRIPTION),
        (name = Snapshot::ENTITY_NAME_PLURAL, description = Snapshot::ENTITY_DESCRIPTION),
        (name = Credential::ENTITY_NAME_PLURAL, description = Credential::ENTITY_DESCRIPTION),
        (name = Subnet::ENTITY_NAME_PLURAL, description = Subnet::ENTITY_DESCRIPTION),
        (name = Tag::ENTITY_NAME_PLURAL, description = Tag::ENTITY_DESCRIPTION),
        (name = TagGroup::ENTITY_NAME_PLURAL, description = TagGroup::ENTITY_DESCRIPTION),
        (name = Topology::ENTITY_NAME_PLURAL, description = Topology::ENTITY_DESCRIPTION),
        (name = User::ENTITY_NAME_PLURAL, description = User::ENTITY_DESCRIPTION),
        (name = Vlan::ENTITY_NAME_PLURAL, description = Vlan::ENTITY_DESCRIPTION),
        // Non-entity tags with inline descriptions
        (name = tags::INTERNAL, description = "Internal endpoints for system operations. Not part of the public API."),
        (name = tags::SEARCH, description = "Search every entity type the caller can list, by text and tags."),
        (name = tags::SYSTEM, description = "The server's release version and the API version it speaks."),
    )
)]
pub struct ApiDoc;

/// Merge the base configuration with paths/schemas/tags collected from handlers
pub fn build_openapi(paths_from_handlers: OpenApi) -> OpenApi {
    let mut base = ApiDoc::openapi();

    // Replace version placeholder in description
    if let Some(ref mut description) = base.info.description {
        *description = description.replace("{{SERVER_VERSION}}", SERVER_VERSION);
    }

    // Merge paths from handlers
    base.paths.paths.extend(paths_from_handlers.paths.paths);

    // Merge schemas from handlers
    if let Some(handler_components) = paths_from_handlers.components {
        if let Some(ref mut base_components) = base.components {
            base_components.schemas.extend(handler_components.schemas);
        } else {
            base.components = Some(handler_components);
        }
    }

    // Merge tags from handlers
    if let Some(handler_tags) = paths_from_handlers.tags {
        if let Some(ref mut base_tags) = base.tags {
            base_tags.extend(handler_tags);
        } else {
            base.tags = Some(handler_tags);
        }
    }

    // Add security schemes
    add_security_schemes(&mut base);

    // Fix schema examples that utoipa doesn't handle well
    fix_schema_examples(&mut base);

    // Carry the response-envelope docs onto every generic instantiation
    propagate_envelope_descriptions(&mut base);

    // Define the unit-type schema utoipa references but never emits
    add_unit_schema(&mut base);

    // Sanitize operationIds: CRUD macros build them from ENTITY_NAME constants which
    // contain spaces for multi-word entities (e.g. "list_Daemon API Keys"). Normalize
    // to lowercase with underscores so they're valid identifiers.
    sanitize_operation_ids(&mut base);

    base
}

/// Fix schema examples that utoipa doesn't properly generate for nested optional types
fn fix_schema_examples(spec: &mut OpenApi) {
    let Some(ref mut components) = spec.components else {
        return;
    };

    // Add proper example to PaginationMeta schema
    if let Some(RefOr::T(Schema::Object(schema))) = components.schemas.get_mut("PaginationMeta") {
        schema.example = Some(json!({
            "total_count": 142,
            "limit": 50,
            "offset": 0,
            "has_more": true
        }));
    }
}

/// Copy the response-envelope field descriptions onto every generic instantiation.
///
/// `ApiResponse<T>`/`PaginatedApiResponse<T>` document their own fields, but utoipa
/// emits one schema per `T` and only carries the doc comments through for some of
/// them. Without this, `data` shows up undescribed on most endpoints even though the
/// Rust field is documented.
fn propagate_envelope_descriptions(spec: &mut OpenApi) {
    const FIELD_DOCS: [(&str, &str); 4] = [
        (
            "success",
            "`true` when the request succeeded. `false` responses carry `error` instead of `data`.",
        ),
        ("data", "The result payload. Omitted on failure."),
        (
            "error",
            "Human-readable failure message. Omitted on success.",
        ),
        ("meta", "API and server version metadata."),
    ];

    let Some(ref mut components) = spec.components else {
        return;
    };

    for (name, schema) in components.schemas.iter_mut() {
        if !(name.starts_with("ApiResponse") || name.starts_with("PaginatedApiResponse")) {
            continue;
        }
        let RefOr::T(Schema::Object(object)) = schema else {
            continue;
        };
        for (field, doc) in FIELD_DOCS {
            let Some(RefOr::T(property)) = object.properties.get_mut(field) else {
                continue;
            };
            let description = match property {
                Schema::Object(o) => &mut o.description,
                Schema::Array(a) => &mut a.description,
                Schema::OneOf(o) => &mut o.description,
                Schema::AllOf(a) => &mut a.description,
                Schema::AnyOf(a) => &mut a.description,
                _ => continue,
            };
            if description.is_none() {
                *description = Some(doc.to_string());
            }
        }
    }
}

/// Register the schema utoipa references but never emits for the unit type.
///
/// `ApiResponse<()>` (the empty-success envelope) points `data` at a `TupleUnit`
/// component that nothing defines, leaving a dangling `$ref` that breaks renderers
/// and generated clients.
fn add_unit_schema(spec: &mut OpenApi) {
    let Some(ref mut components) = spec.components else {
        return;
    };
    components
        .schemas
        .entry("TupleUnit".to_string())
        .or_insert(RefOr::T(Schema::Object(
            utoipa::openapi::ObjectBuilder::new()
                .description(Some(
                    "No payload. Present only so the envelope keeps its shape.",
                ))
                .build(),
        )));
}

/// Normalize operationIds: lowercase and replace spaces with underscores.
///
/// CRUD macros build operationIds via `concatcp!` with `ENTITY_NAME_*` constants that may
/// contain spaces for multi-word entities (e.g. "list_Daemon API Keys" → "list_daemon_api_keys").
fn sanitize_operation_ids(spec: &mut OpenApi) {
    for item in spec.paths.paths.values_mut() {
        for op in [
            &mut item.get,
            &mut item.post,
            &mut item.put,
            &mut item.delete,
            &mut item.patch,
            &mut item.head,
            &mut item.options,
            &mut item.trace,
        ] {
            if let Some(op) = op
                && let Some(ref mut id) = op.operation_id
            {
                *id = id.to_lowercase().replace(' ', "_");
            }
        }
    }
}

/// Add security scheme definitions to the OpenAPI spec
fn add_security_schemes(spec: &mut OpenApi) {
    let components = spec.components.get_or_insert_with(Components::default);

    // User API key authentication (most common for API consumers)
    components.security_schemes.insert(
        "user_api_key".to_string(),
        RefOr::T(SecurityScheme::ApiKey(ApiKey::Header(
            ApiKeyValue::with_description(
                "Authorization",
                "User API key (Bearer scp_u_...). Create in Platform > API Keys.",
            ),
        ))),
    );

    // Daemon API key authentication
    components.security_schemes.insert(
        "daemon_api_key".to_string(),
        RefOr::T(SecurityScheme::ApiKey(ApiKey::Header(
            ApiKeyValue::with_description(
                "Authorization",
                "Daemon API key (Bearer scp_d_...). Requires X-Daemon-ID header.",
            ),
        ))),
    );

    // Session cookie authentication (used by web UI)
    components.security_schemes.insert(
        "session".to_string(),
        RefOr::T(SecurityScheme::ApiKey(ApiKey::Cookie(
            ApiKeyValue::with_description(
                "session_id",
                "Browser session cookie. Obtained via /api/auth/login.",
            ),
        ))),
    );
}

/// Remove operations tagged "internal" from a path item.
///
/// Checks each HTTP method individually so that public operations sharing a path
/// with internal ones (e.g. GET + DELETE on `/{id}` alongside an internal PUT)
/// are preserved.
fn strip_internal_operations(item: &mut PathItem) {
    macro_rules! strip_if_internal {
        ($($method:ident),*) => {
            $(
                if let Some(ref op) = item.$method {
                    if op.tags.as_ref().is_some_and(|tags| tags.contains(&INTERNAL_TAG.to_string())) {
                        item.$method = None;
                    }
                }
            )*
        };
    }
    strip_if_internal!(get, post, put, delete, patch, head, options, trace);
}

/// Check if a path item has at least one operation remaining.
fn has_any_operations(item: &PathItem) -> bool {
    item.get.is_some()
        || item.post.is_some()
        || item.put.is_some()
        || item.delete.is_some()
        || item.patch.is_some()
        || item.head.is_some()
        || item.options.is_some()
        || item.trace.is_some()
}

/// Filter out operations tagged with "internal" from the OpenAPI spec.
/// Used to create a public documentation version while keeping the full spec
/// for client generation.
///
/// Works at the operation level rather than the path level so that public
/// operations sharing a path with internal ones are preserved.
pub fn filter_internal_paths(spec: &OpenApi) -> OpenApi {
    let mut filtered = spec.clone();

    // Strip internal operations from each path, then remove empty paths
    for item in filtered.paths.paths.values_mut() {
        strip_internal_operations(item);
    }
    filtered
        .paths
        .paths
        .retain(|_path, item| has_any_operations(item));

    // Remove the "internal" tag from the tags list
    if let Some(ref mut tags) = filtered.tags {
        tags.retain(|tag| tag.name != INTERNAL_TAG);
    }

    filtered
}

/// The full spec: every registered route, internal endpoints included. The
/// TypeScript client is generated from this.
pub fn full_spec() -> OpenApi {
    build_openapi(crate::server::shared::handlers::factory::collect_all_openapi_routes())
}

/// The spec with internal endpoints removed, for the docs site and external clients.
pub fn public_spec() -> OpenApi {
    filter_internal_paths(&full_spec())
}

/// Write a spec to `path` as pretty-printed JSON.
pub fn write_spec(spec: &OpenApi, path: &std::path::Path) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(spec).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

#[cfg(test)]
mod conventions;
#[cfg(test)]
mod lint;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// Whether a GET operation is one of the list-shaped reads whose query parameters the
    /// frontend filters and orders through: a list, an export, or a field-values count.
    fn is_list_shaped(op: &Value) -> bool {
        let id = op["operationId"].as_str().unwrap_or_default();
        let orders = op["parameters"].as_array().is_some_and(|params| {
            params
                .iter()
                .any(|p| p["schema"].to_string().contains("OrderField"))
        });
        id.starts_with("list_") || id.ends_with("_field_values") || orders
    }

    /// The `*OrderField` enums and the list operations' query parameters reach the frontend only
    /// through the committed `ui/static/openapi.json`, and nothing else regenerates it. Scoped to
    /// those, so unrelated drift elsewhere in the spec does not fail this.
    #[test]
    fn committed_spec_matches_order_fields_and_list_parameters() {
        let generated = serde_json::to_value(super::full_spec()).unwrap();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/static/openapi.json");
        let committed: Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read openapi.json"))
                .expect("parse openapi.json");

        let mut drift = Vec::new();

        let schemas = generated["components"]["schemas"].as_object().unwrap();
        for (name, schema) in schemas.iter().filter(|(n, _)| n.ends_with("OrderField")) {
            if committed["components"]["schemas"][name] != *schema {
                drift.push(format!("schema {name}"));
            }
        }

        for (path, item) in generated["paths"].as_object().unwrap() {
            let op = &item["get"];
            if op.is_null() || !is_list_shaped(op) {
                continue;
            }
            let id = op["operationId"].as_str().unwrap_or(path);
            if committed["paths"][path]["get"]["parameters"] != op["parameters"] {
                drift.push(format!("operation {id} ({path}) parameters"));
            }
        }

        assert!(
            drift.is_empty(),
            "ui/static/openapi.json is stale for: {}. Run `make generate-types`.",
            drift.join(", ")
        );
    }
}

use crate::server::shared::logos::Logo;
use crate::server::shared::telemetry::{Disclosed, Withheld};
use anyhow::{Result, anyhow};
use openidconnect::{
    Audience, AuthenticationFlow, AuthorizationCode, ClientId, ClientSecret, CsrfToken, IssuerUrl,
    Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{
        CoreClient, CoreIdToken, CoreIdTokenClaims, CoreIdTokenVerifier, CoreProviderMetadata,
        CoreResponseType,
    },
    reqwest::Client as ReqwestClient,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::server::config::DeploymentType;
use crate::server::metrics::dependency::{
    ClassifyFailure, Dependency, DependencyError, DependencyOutcome, observe, record,
};
use crate::server::shared::trusted_ca::is_untrusted_certificate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcPendingAuth {
    pub pkce_verifier: String,
    pub nonce: String,
    pub csrf_token: String,
    pub flow: OidcFlow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcRegisterParams<'a> {
    pub terms_accepted: bool,
    pub deployment_type: DeploymentType,
    pub provider_slug: &'a str,
    pub code: &'a str,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OidcFlow {
    Login,
    Register,
    Link,
}

#[derive(Debug, Clone)]
pub struct OidcUserInfo {
    pub subject: String,
    pub email: Option<String>,
    /// The provider's `email_verified` claim for `email`, read from the same id token.
    /// Only an explicit `true` counts; an absent claim means unverified.
    pub email_verified: bool,
    pub name: Option<String>,
}

impl From<&CoreIdTokenClaims> for OidcUserInfo {
    fn from(claims: &CoreIdTokenClaims) -> Self {
        Self {
            subject: claims.subject().to_string(),
            email: claims.email().map(|e| e.to_string()),
            email_verified: claims.email_verified() == Some(true),
            name: claims
                .name()
                .and_then(|n| n.get(None).map(|s| s.to_string())),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OidcProviderConfig {
    pub name: String,
    pub slug: String,
    pub logo: Option<String>,
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    /// Audiences other than `client_id` that this provider's ID tokens may carry. Empty by
    /// default, which rejects any token with an extra audience. Zitadel puts its project ID here.
    #[serde(default)]
    pub trusted_audiences: Vec<String>,
}

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    ToSchema,
    PartialEq,
    Eq,
    Hash,
)]
pub struct OidcProviderMetadata {
    /// Display name of the identity provider, shown on the login button.
    #[telemetry(reason = "the operator's name for an identity provider in the server config")]
    #[schema(value_type = String)]
    pub name: Disclosed<String>,
    /// URL-safe identifier used in the provider's login and link endpoints.
    #[telemetry(
        reason = "the operator's identifier for an identity provider in the server config"
    )]
    #[schema(value_type = String)]
    pub slug: Disclosed<String>,
    /// Logo to show on the login button, when the provider has one configured.
    // Telemetry receives `has_logo`.
    #[schema(value_type = Option<String>)]
    pub logo: Withheld<Option<String>>,
}

impl OidcProviderConfig {
    pub fn to_metadata(&self) -> OidcProviderMetadata {
        OidcProviderMetadata {
            name: self.name.clone().into(),
            slug: self.slug.clone().into(),
            logo: self.logo.clone().into(),
        }
    }

    /// The configured logo, when it is an https URL or a path on this server such as
    /// `/logos/catalog/Authentik.svg`. Any other value is dropped with a warning
    /// naming the provider, and its button renders without a logo.
    pub fn servable_logo(&self) -> Option<String> {
        let logo = self.logo.as_deref().filter(|l| !l.is_empty())?;
        if is_servable_logo(logo) {
            return Some(logo.to_string());
        }
        tracing::warn!(
            provider = %self.slug,
            logo = %logo,
            "OIDC provider `{}` has logo `{logo}`, which is neither an https URL nor a path on \
             this server such as /logos/catalog/Authentik.svg. Showing its button \
             without a logo.",
            self.slug,
        );
        None
    }
}

fn is_servable_logo(logo: &str) -> bool {
    if logo.starts_with('/') {
        // `//host/x` and `/\host/x` are protocol-relative: browsers fetch them from another host.
        return !logo.starts_with("//") && !logo.contains('\\');
    }
    url::Url::parse(logo).is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some())
}

/// Identity provider logos bundled with the UI, so `oidc.toml` can point a provider's `logo` at
/// `/logos/catalog/<Logo>.<ext>`, named after its [`Logo`] variant (`/logos/catalog/Authentik.svg`),
/// and load it from this server. `generate-fixtures` downloads them with every other logo.
#[derive(Debug, Clone, Copy, strum::EnumIter, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum IdentityProviderLogo {
    Authelia,
    Authentik,
    Github,
    Gitlab,
    Google,
    Kanidm,
    Keycloak,
    Microsoft,
    MicrosoftEntraId,
    Okta,
    PocketId,
    Zitadel,
}

impl IdentityProviderLogo {
    /// The provider's product name, for the docs' list of bundled logos.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Authelia => "Authelia",
            Self::Authentik => "Authentik",
            Self::Github => "GitHub",
            Self::Gitlab => "GitLab",
            Self::Google => "Google",
            Self::Kanidm => "Kanidm",
            Self::Keycloak => "Keycloak",
            Self::Microsoft => "Microsoft",
            Self::MicrosoftEntraId => "Microsoft Entra ID",
            Self::Okta => "Okta",
            Self::PocketId => "Pocket ID",
            Self::Zitadel => "Zitadel",
        }
    }

    pub fn logo(&self) -> Logo {
        match self {
            Self::Authelia => Logo::Authelia,
            Self::Authentik => Logo::Authentik,
            Self::Github => Logo::GitHub,
            Self::Gitlab => Logo::GitLab,
            Self::Google => Logo::Google,
            Self::Kanidm => Logo::Kanidm,
            Self::Keycloak => Logo::Keycloak,
            Self::Microsoft => Logo::Microsoft,
            Self::MicrosoftEntraId => Logo::EntraId,
            Self::Okta => Logo::Okta,
            Self::PocketId => Logo::PocketId,
            Self::Zitadel => Logo::Zitadel,
        }
    }
}

/// Individual OIDC provider - just handles protocol operations
pub struct OidcProvider {
    pub slug: String,
    pub name: String,
    pub logo: Option<String>,
    issuer_url: String,
    client_id: String,
    client_secret: String,
    /// Extra `aud` values accepted besides `client_id`; see `OidcProviderConfig::trusted_audiences`.
    trusted_audiences: Vec<String>,
    redirect_url: String,
    /// Shared client built by `OidcService::new`, carrying any extra trusted CA roots.
    http_client: ReqwestClient,
}

impl From<&OidcProvider> for OidcProviderMetadata {
    fn from(provider: &OidcProvider) -> Self {
        Self {
            name: provider.name.clone().into(),
            slug: provider.slug.clone().into(),
            logo: provider.logo.clone().into(),
        }
    }
}

impl OidcProvider {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        slug: String,
        name: String,
        logo: Option<String>,
        issuer_url: String,
        client_id: String,
        client_secret: String,
        trusted_audiences: Vec<String>,
        redirect_url: String,
        http_client: ReqwestClient,
    ) -> Self {
        Self {
            slug,
            name,
            logo,
            issuer_url,
            client_id,
            client_secret,
            trusted_audiences,
            redirect_url,
            http_client,
        }
    }

    /// Fetch the issuer's discovery document. openidconnect's error shows only "Request
    /// failed", so the full cause is logged here, and an untrusted certificate is named as such
    /// rather than left to read like an unreachable host.
    async fn discover(&self) -> Result<CoreProviderMetadata> {
        let issuer_url = IssuerUrl::new(self.issuer_url.clone())?;
        observe(
            Dependency::Oidc,
            CoreProviderMetadata::discover_async(issuer_url, &self.http_client),
        )
        .await
        .map_err(|e| {
            let outcome = e.outcome();
            let cause =
                std::iter::successors(Some(&e as &(dyn std::error::Error + 'static)), |e| {
                    e.source()
                })
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(": ");
            tracing::warn!(
                provider = %self.slug,
                issuer = %self.issuer_url,
                error = %cause,
                "OIDC discovery failed"
            );
            let message = if is_untrusted_certificate(&e) {
                "the issuer's TLS certificate is signed by a CA this server doesn't trust. \
                 If it's a private CA, set SCANOPY_TRUSTED_CA_BUNDLE to its PEM file"
                    .to_string()
            } else {
                format!("{e}. Check that the issuer URL is reachable from the server")
            };
            DependencyError::new(Dependency::Oidc, outcome, message).into()
        })
    }

    /// Generate authorization URL for user to visit
    pub async fn authorize_url(&self, flow: OidcFlow) -> Result<(String, OidcPendingAuth)> {
        let provider_metadata = self.discover().await?;

        let client = CoreClient::from_provider_metadata(
            provider_metadata,
            ClientId::new(self.client_id.clone()),
            Some(ClientSecret::new(self.client_secret.clone())),
        )
        .set_redirect_uri(RedirectUrl::new(self.redirect_url.clone())?);

        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

        let (auth_url, csrf_token, nonce) = client
            .authorize_url(
                AuthenticationFlow::<CoreResponseType>::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("openid".to_string()))
            .add_scope(Scope::new("email".to_string()))
            .add_scope(Scope::new("profile".to_string()))
            .set_pkce_challenge(pkce_challenge)
            .url();

        let pending_auth = OidcPendingAuth {
            pkce_verifier: pkce_verifier.secret().clone(),
            nonce: nonce.secret().clone(),
            csrf_token: csrf_token.secret().clone(),
            flow,
        };

        Ok((auth_url.to_string(), pending_auth))
    }

    /// Exchange authorization code for user info
    pub async fn exchange_code(
        &self,
        code: &str,
        pending_auth: &OidcPendingAuth,
    ) -> Result<OidcUserInfo> {
        let provider_metadata = self.discover().await?;

        let client = CoreClient::from_provider_metadata(
            provider_metadata,
            ClientId::new(self.client_id.clone()),
            Some(ClientSecret::new(self.client_secret.clone())),
        )
        .set_redirect_uri(RedirectUrl::new(self.redirect_url.clone())?);

        let pkce_verifier = PkceCodeVerifier::new(pending_auth.pkce_verifier.clone());
        let nonce = Nonce::new(pending_auth.nonce.clone());

        let request = client
            .exchange_code(AuthorizationCode::new(code.to_string()))?
            .set_pkce_verifier(pkce_verifier);
        let token_response = observe(Dependency::Oidc, request.request_async(&self.http_client))
            .await
            .map_err(|e| DependencyError::new(Dependency::Oidc, e.outcome(), e.to_string()))?;

        // A token response without a valid ID token is the provider's failure, counted
        // separately from the exchange itself, which succeeded.
        let invalid_response = |message: String| {
            record(Dependency::Oidc, DependencyOutcome::InvalidResponse);
            DependencyError::new(
                Dependency::Oidc,
                DependencyOutcome::InvalidResponse,
                message,
            )
        };
        let id_token = token_response
            .id_token()
            .ok_or_else(|| invalid_response("No ID token in response".to_string()))?;

        let claims = self
            .verified_claims(id_token, client.id_token_verifier(), &nonce)
            .map_err(|e| invalid_response(e.to_string()))?;

        Ok(claims.into())
    }

    /// Verify the ID token's signature and claims. Audiences besides `client_id` must be listed
    /// in `trusted_audiences`, and a token with several audiences must name this client in
    /// `azp` (OIDC Core §3.1.3.7 steps 4-5), which openidconnect leaves to the caller.
    fn verified_claims<'t>(
        &self,
        id_token: &'t CoreIdToken,
        verifier: CoreIdTokenVerifier<'_>,
        nonce: &Nonce,
    ) -> Result<&'t CoreIdTokenClaims> {
        let slug = self.slug.clone();
        let trusted_audiences = self.trusted_audiences.clone();
        let verifier = verifier.set_other_audience_verifier_fn(move |aud: &Audience| {
            let trusted = trusted_audiences.iter().any(|t| t == aud.as_str());
            if !trusted {
                tracing::warn!(
                    provider = %slug,
                    audience = %aud.as_str(),
                    "OIDC ID token carries untrusted audience `{}`. If this provider adds it to \
                     every token (Zitadel adds its project ID), add it to trusted_audiences for \
                     provider `{slug}` in oidc.toml",
                    aud.as_str(),
                );
            }
            trusted
        });

        let claims = id_token.claims(&verifier, nonce)?;

        if claims.audiences().len() > 1 {
            let azp = claims.authorized_party().map(|azp| azp.as_str());
            if azp != Some(self.client_id.as_str()) {
                tracing::warn!(
                    provider = %self.slug,
                    azp = ?azp,
                    "OIDC ID token has several audiences but its azp claim is not this client's \
                     client_id"
                );
                return Err(anyhow!(
                    "Invalid authorized party: expected `{}`, found {}",
                    self.client_id,
                    azp.map_or("none".to_string(), |azp| format!("`{azp}`"))
                ));
            }
        }

        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::trusted_ca::test_support::serve_test_tls;
    use chrono::Duration;
    use openidconnect::{
        EmptyAdditionalClaims, EndUserEmail, EndUserName, JsonWebKeySet, StandardClaims,
        SubjectIdentifier,
        core::{CoreHmacKey, CoreJwsSigningAlgorithm},
    };

    const ISSUER: &str = "https://idp.example.com";
    const CLIENT_ID: &str = "scanopy-client";
    const CLIENT_SECRET: &str = "scanopy-client-secret-that-is-long-enough";
    const NONCE: &str = "test-nonce";

    fn provider() -> OidcProvider {
        provider_trusting(&[])
    }

    fn provider_trusting(trusted_audiences: &[&str]) -> OidcProvider {
        OidcProvider::new(
            "idp".to_string(),
            "IdP".to_string(),
            None,
            ISSUER.to_string(),
            CLIENT_ID.to_string(),
            CLIENT_SECRET.to_string(),
            trusted_audiences
                .iter()
                .map(|aud| aud.to_string())
                .collect(),
            "https://scanopy.example/api/auth/oidc/idp/callback".to_string(),
            crate::server::shared::outbound::local_client()
                .build()
                .unwrap(),
        )
    }

    /// The verifier `exchange_code` gets from `CoreClient::id_token_verifier`, set up for HS256
    /// tokens signed with the client secret so tests need no provider JWKS.
    fn verifier() -> CoreIdTokenVerifier<'static> {
        CoreIdTokenVerifier::new_confidential_client(
            ClientId::new(CLIENT_ID.to_string()),
            ClientSecret::new(CLIENT_SECRET.to_string()),
            IssuerUrl::new(ISSUER.to_string()).unwrap(),
            JsonWebKeySet::new(vec![]),
        )
        .set_allowed_algs([CoreJwsSigningAlgorithm::HmacSha256])
    }

    /// Valid claims for `CLIENT_ID`; tests change one thing at a time.
    fn claims(audiences: &[&str]) -> CoreIdTokenClaims {
        let now = crate::server::shared::clock::now();
        CoreIdTokenClaims::new(
            IssuerUrl::new(ISSUER.to_string()).unwrap(),
            audiences
                .iter()
                .map(|aud| Audience::new(aud.to_string()))
                .collect(),
            now + Duration::minutes(5),
            now,
            StandardClaims::new(SubjectIdentifier::new("user-1".to_string()))
                .set_email(Some(EndUserEmail::new("user@example.com".to_string())))
                .set_name(Some(EndUserName::new("Test User".to_string()).into())),
            EmptyAdditionalClaims {},
        )
        .set_nonce(Some(Nonce::new(NONCE.to_string())))
    }

    fn sign_with(claims: CoreIdTokenClaims, secret: &str) -> CoreIdToken {
        CoreIdToken::new(
            claims,
            &CoreHmacKey::new(secret.as_bytes()),
            CoreJwsSigningAlgorithm::HmacSha256,
            None,
            None,
        )
        .unwrap()
    }

    fn sign(claims: CoreIdTokenClaims) -> CoreIdToken {
        sign_with(claims, CLIENT_SECRET)
    }

    fn verify(provider: &OidcProvider, token: &CoreIdToken) -> Result<OidcUserInfo> {
        provider
            .verified_claims(token, verifier(), &Nonce::new(NONCE.to_string()))
            .map(OidcUserInfo::from)
    }

    // Regression tests: behaviour every provider had before `trusted_audiences` existed.

    #[test]
    fn a_single_audience_token_yields_the_user() {
        let user = verify(&provider(), &sign(claims(&[CLIENT_ID]))).unwrap();
        assert_eq!(user.subject, "user-1");
        assert_eq!(user.email.as_deref(), Some("user@example.com"));
        assert_eq!(user.name.as_deref(), Some("Test User"));
    }

    #[test]
    fn a_single_audience_token_passes_whatever_its_azp() {
        let token = sign(
            claims(&[CLIENT_ID]).set_authorized_party(Some(ClientId::new("other-client".into()))),
        );
        assert!(verify(&provider(), &token).is_ok());
    }

    #[test]
    fn an_extra_audience_is_rejected_without_config() {
        let err = verify(&provider(), &sign(claims(&[CLIENT_ID, "project-1"]))).unwrap_err();
        assert!(err.to_string().contains("project-1"), "{err}");
    }

    #[test]
    fn a_token_from_another_issuer_is_rejected() {
        let mut claims = claims(&[CLIENT_ID]);
        claims = claims.set_issuer(IssuerUrl::new("https://evil.example.com".into()).unwrap());
        assert!(verify(&provider(), &sign(claims)).is_err());
    }

    #[test]
    fn a_token_with_the_wrong_nonce_is_rejected() {
        let token = sign(claims(&[CLIENT_ID]).set_nonce(Some(Nonce::new("other".into()))));
        assert!(verify(&provider(), &token).is_err());
    }

    #[test]
    fn an_expired_token_is_rejected() {
        let token = sign(
            claims(&[CLIENT_ID])
                .set_expiration(crate::server::shared::clock::now() - Duration::minutes(1)),
        );
        assert!(verify(&provider(), &token).is_err());
    }

    #[test]
    fn a_token_signed_with_another_key_is_rejected() {
        let token = sign_with(
            claims(&[CLIENT_ID]),
            "a-different-secret-of-similar-length!!",
        );
        assert!(verify(&provider(), &token).is_err());
    }

    #[test]
    fn a_provider_without_trusted_audiences_still_parses() {
        let toml = r#"
            [[oidc_providers]]
            name = "Authentik"
            slug = "authentik"
            issuer_url = "https://auth.example.com"
            client_id = "id"
            client_secret = "secret"
        "#;
        let env = r#"[{name="Authentik",slug="authentik",issuer_url="https://auth.example.com",client_id="id",client_secret="secret"}]"#;

        for providers in [parse_toml(toml), parse_env(env)] {
            assert_eq!(providers.len(), 1);
            assert_eq!(providers[0].client_id, "id");
            assert!(providers[0].trusted_audiences.is_empty());
        }
    }

    fn parse_toml(toml: &str) -> Vec<OidcProviderConfig> {
        use figment::providers::Format;
        figment::Figment::from(figment::providers::Toml::string(toml))
            .extract_inner("oidc_providers")
            .unwrap()
    }

    /// Parse the way `Env::prefixed("SCANOPY_")` parses `SCANOPY_OIDC_PROVIDERS`, which is also
    /// where `SCANOPY_OIDC_PROVIDERS_FILE` lands after `apply_file_env_vars`.
    fn parse_env(value: &str) -> Vec<OidcProviderConfig> {
        let value: figment::value::Value = value.parse().unwrap();
        figment::Figment::from(figment::providers::Serialized::default(
            "oidc_providers",
            value,
        ))
        .extract_inner("oidc_providers")
        .unwrap()
    }

    /// An issuer behind a certificate the server doesn't trust must say so, not read like an
    /// unreachable host. openidconnect hides the cause in its Display, so this checks that it
    /// is still reachable through the error's source chain.
    #[tokio::test]
    async fn an_untrusted_issuer_certificate_is_named_in_the_error() {
        let port = serve_test_tls().await;
        let provider = OidcProvider::new(
            "private".to_string(),
            "Private".to_string(),
            None,
            format!("https://localhost:{port}"),
            "client".to_string(),
            "secret".to_string(),
            vec![],
            "https://scanopy.example/api/auth/oidc/private/callback".to_string(),
            crate::server::shared::outbound::local_client()
                .build()
                .unwrap(),
        );

        let err = provider.authorize_url(OidcFlow::Login).await.unwrap_err();
        assert!(
            err.to_string().contains("SCANOPY_TRUSTED_CA_BUNDLE"),
            "{err}"
        );
    }

    // trusted_audiences and azp (GH #766).

    /// Zitadel's shape: `aud` holds the client ID and the project ID, `azp` the client ID.
    fn zitadel_claims(audiences: &[&str]) -> CoreIdTokenClaims {
        claims(audiences).set_authorized_party(Some(ClientId::new(CLIENT_ID.into())))
    }

    #[test]
    fn a_listed_extra_audience_passes() {
        let token = sign(zitadel_claims(&[CLIENT_ID, "project-1"]));
        assert!(verify(&provider_trusting(&["project-1"]), &token).is_ok());
    }

    #[test]
    fn an_unlisted_extra_audience_is_rejected() {
        let token = sign(zitadel_claims(&[CLIENT_ID, "project-1", "project-2"]));
        let err = verify(&provider_trusting(&["project-1"]), &token).unwrap_err();
        assert!(err.to_string().contains("project-2"), "{err}");
    }

    #[test]
    fn listed_audiences_without_the_client_id_are_rejected() {
        let token = sign(zitadel_claims(&["project-1", "project-2"]));
        let err = verify(&provider_trusting(&["project-1", "project-2"]), &token).unwrap_err();
        assert!(err.to_string().contains(CLIENT_ID), "{err}");
    }

    #[test]
    fn several_audiences_without_azp_are_rejected() {
        let token = sign(claims(&[CLIENT_ID, "project-1"]));
        assert!(verify(&provider_trusting(&["project-1"]), &token).is_err());
    }

    #[test]
    fn several_audiences_with_a_foreign_azp_are_rejected() {
        let token = sign(
            claims(&[CLIENT_ID, "project-1"])
                .set_authorized_party(Some(ClientId::new("project-1".into()))),
        );
        assert!(verify(&provider_trusting(&["project-1"]), &token).is_err());
    }

    #[test]
    fn trusted_audiences_parse_from_toml_and_env() {
        let toml = r#"
            [[oidc_providers]]
            name = "Zitadel"
            slug = "zitadel"
            issuer_url = "https://zitadel.example.com"
            client_id = "id"
            client_secret = "secret"
            trusted_audiences = ["project-1"]
        "#;
        let env = r#"[{name="Zitadel",slug="zitadel",issuer_url="https://zitadel.example.com",client_id="id",client_secret="secret",trusted_audiences=["project-1"]}]"#;

        for providers in [parse_toml(toml), parse_env(env)] {
            assert_eq!(
                providers[0].trusted_audiences,
                vec!["project-1".to_string()]
            );
        }
    }

    fn servable_logo(logo: &str) -> Option<String> {
        let toml = format!(
            r#"
            [[oidc_providers]]
            name = "Authentik"
            slug = "authentik"
            logo = '{logo}'
            issuer_url = "https://auth.example.com"
            client_id = "id"
            client_secret = "secret"
        "#
        );
        parse_toml(&toml)[0].servable_logo()
    }

    #[test]
    fn https_urls_and_paths_on_this_server_are_kept() {
        for logo in [
            "https://cdn.example.com/authentik.svg",
            "/logos/catalog/Authentik.svg",
            "/logos/custom/acme logo.png",
        ] {
            assert_eq!(servable_logo(logo).as_deref(), Some(logo));
        }
    }

    #[test]
    fn logos_from_other_hosts_or_schemes_are_dropped() {
        for logo in [
            "http://cdn.example.com/authentik.svg",
            "//cdn.example.com/authentik.svg",
            "/\\cdn.example.com/authentik.svg",
            "javascript:alert(1)",
            "data:image/svg+xml;base64,PHN2Zy8+",
            "logos/authentik.svg",
            "ftp://cdn.example.com/authentik.svg",
            "",
        ] {
            assert_eq!(servable_logo(logo), None, "{logo}");
        }
    }
}

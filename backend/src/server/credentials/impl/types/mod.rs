use crate::server::{
    credentials::r#impl::mapping::{
        ContainerProxyQueryCredential, ContainerSocketQueryCredential, CredentialQueryPayload,
        ResolvableSecret, ResolvableValue,
    },
    ports::r#impl::base::PortType,
    services::r#impl::definitions::ServiceDefinition,
};
use anyhow::Error;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumDiscriminants, EnumIter};
use strum_macros::{IntoStaticStr, VariantNames};
use utoipa::ToSchema;

pub mod container_proxy;
pub mod instant_on;
pub mod libvirt;
pub mod paths;
pub mod proxmox;
pub mod snmp;
pub mod ssh;
pub mod ssh_script;
pub mod unifi;
pub mod wake_on_lan;

mod defaults;
mod fields;
mod integration;
mod metadata;
mod secrets;

pub use defaults::SeededDefault;
pub use fields::{CredentialOsFields, DAEMON_OS_FIELD, TARGET_OS_FIELD};
pub use integration::{CredentialFreeDetection, CredentialIntegration, InterfaceViewScope};
pub use metadata::{
    CredentialAssignment, CredentialCategory, CredentialHostAssignment, CredentialRole,
    ReachDeclaration, UpstreamSupport,
};
pub use paths::{CredentialPath, DaemonPath, DaemonSocket, HostPath, OsFamily};
// `Target` is the strum-discriminant of `IntegrationTarget` (single source of truth for the
// scope scheme); re-export it here so `CredentialType::targets()` and existing imports resolve.
pub use super::mapping::Target;
pub use secrets::{
    ExposeSecretsGuard, FileOrInline, REDACTED_SECRET_SENTINEL, SecretValue,
    deserialize_optional_file_or_inline, deserialize_optional_secret_value, serialize_secret_value,
};

// Re-export SnmpVersion and v3 protocol enums from snmp submodule
pub use snmp::{
    SnmpV3AuthProtocol, SnmpV3PrivProtocol, SnmpV3Security, SnmpV3SecurityLevel, SnmpVersion,
};

pub use instant_on::InstantOnQueryCredential;
pub use proxmox::{ProxmoxQueryCredential, default_proxmox_port};
pub use ssh::{
    ScriptSource, SshAuth, SshLogin, SshQueryCredential, default_ssh_port,
    default_ssh_timeout_seconds,
};
pub use unifi::{UnifiAuth, UnifiQueryCredential, default_unifi_port, default_unifi_site};
pub use wake_on_lan::{
    WakeOnLanQueryCredential, default_wake_on_lan_port, default_wake_on_lan_wait_seconds,
};

fn default_docker_port() -> u16 {
    PortType::Docker.number()
}

pub(crate) fn default_gnmi_port() -> u16 {
    9339
}

/// Universal credential type — tagged enum stored as JSONB.
/// Each variant represents a different credential protocol/method.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Serialize,
    Deserialize,
    ToSchema,
    EnumDiscriminants,
    IntoStaticStr,
    VariantNames,
)]
#[strum_discriminants(derive(
    Display,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumIter,
    utoipa::ToSchema
))]
#[serde(tag = "type")]
pub enum CredentialType {
    /// SNMP community string, tried over SNMPv2c and then SNMPv1, so one credential also reaches
    /// devices that only answer v1.
    #[schema(title = "SnmpCommunity")]
    SnmpCommunity {
        /// SNMP community string.
        community: SecretValue,
    },
    /// SNMPv3 USM — security name, plus the authentication and privacy material its security
    /// level uses.
    #[schema(title = "SnmpV3")]
    SnmpV3 {
        /// USM security (user) name.
        security_name: String,
        /// Security level and the authentication / privacy material it uses.
        #[serde(flatten)]
        security: SnmpV3Security<SecretValue>,
        /// Optional context name (default/empty context used if unset).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_name: Option<String>,
    },
    /// gNMI (gRPC Network Management Interface) credentials, for OpenConfig-speaking network
    /// devices. Target IP determined from host ip_addresses at scan time, like SNMP.
    #[schema(title = "Gnmi")]
    Gnmi {
        /// gNMI port. 9339 is IANA's; some NOSes listen on 6030 or 57400 instead.
        #[serde(default = "default_gnmi_port")]
        port: u16,
        /// Username, sent as gRPC `username` metadata (the openconfig convention).
        username: String,
        /// Password, sent as gRPC `password` metadata.
        password: SecretValue,
        /// Use TLS. Off means plaintext gRPC (h2c) — the out-of-the-box mode of several NOSes
        /// (ArcOS among them: its server stays plaintext until transport-security is enabled).
        #[serde(default)]
        tls: bool,
        /// Accept any server certificate. Only meaningful with `tls` — NOS gRPC endpoints
        /// commonly ship self-signed certs.
        #[serde(default)]
        skip_verify: bool,
    },
    /// Docker API proxy credentials. Target IP determined from host ip_addresses at scan time.
    #[schema(title = "DockerProxy")]
    DockerProxy {
        /// Port for the Docker API proxy (default 2375)
        #[serde(default = "default_docker_port")]
        port: u16,
        /// Optional URL path prefix (e.g. "/v1.43")
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// PEM-encoded public certificate — inline or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_file_or_inline"
        )]
        ssl_cert: Option<FileOrInline>,
        /// Private key — inline PEM content or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_secret_value"
        )]
        ssl_key: Option<SecretValue>,
        /// PEM-encoded CA chain — inline or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_file_or_inline"
        )]
        ssl_chain: Option<FileOrInline>,
    },
    /// Local Docker socket access on the daemon host. `socket_path` optionally repoints the
    /// socket (non-default `DOCKER_HOST`); blank ⇒ the daemon auto-detects (bollard defaults).
    #[schema(title = "DockerSocket")]
    DockerSocket {
        /// Path to the Docker socket. Blank lets the daemon auto-detect it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        socket_path: Option<DaemonSocket>,
    },
    /// Podman API proxy credentials. Podman exposes a Docker-compatible REST API,
    /// so the fields mirror `DockerProxy`. Target IP determined from host
    /// ip_addresses at scan time.
    #[schema(title = "PodmanProxy")]
    PodmanProxy {
        /// Port for the Podman API proxy (default 2375)
        #[serde(default = "default_docker_port")]
        port: u16,
        /// Optional URL path prefix (e.g. "/v1.43")
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// PEM-encoded public certificate — inline or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_file_or_inline"
        )]
        ssl_cert: Option<FileOrInline>,
        /// Private key — inline PEM content or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_secret_value"
        )]
        ssl_key: Option<SecretValue>,
        /// PEM-encoded CA chain — inline or file path on daemon host
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_file_or_inline"
        )]
        ssl_chain: Option<FileOrInline>,
    },
    /// Local Podman socket access on the daemon host. `socket_path` optionally repoints the
    /// socket (e.g. rootful `/run/podman/podman.sock` vs rootless
    /// `$XDG_RUNTIME_DIR/podman/podman.sock`); blank ⇒ the daemon auto-detects via
    /// `resolve_podman_socket_path()`.
    #[schema(title = "PodmanSocket")]
    PodmanSocket {
        /// Path to the Podman socket. Blank lets the daemon auto-detect it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        socket_path: Option<DaemonSocket>,
    },
    /// UniFi Network Application (controller) via an API key.
    ///
    /// **UniFi OS only** — a UniFi OS console (443) or UniFi OS Server (11443). The legacy
    /// self-hosted Network Application on 8443 does not support API keys; use
    /// [`CredentialType::UnifiLocalAdmin`] there.
    #[schema(title = "UnifiApiKey")]
    UnifiApiKey {
        /// Controller HTTPS port. 443 for a UniFi OS console, 11443 for UniFi OS Server.
        #[serde(default = "default_unifi_port")]
        port: u16,
        /// Internal site name from the controller URL (`/manage/site/<name>`).
        #[serde(default = "default_unifi_site")]
        site: String,
        /// Network Application API key, sent as `X-API-KEY`.
        api_key: SecretValue,
    },
    /// UniFi Network Application (controller) via a local-admin account.
    ///
    /// Works on every controller type, including the legacy self-hosted Network Application on
    /// 8443. Use a local-only admin account so MFA does not block the login.
    #[schema(title = "UnifiLocalAdmin")]
    UnifiLocalAdmin {
        /// Controller HTTPS port. 443 UniFi OS console, 11443 UniFi OS Server, 8443 legacy.
        #[serde(default = "default_unifi_port")]
        port: u16,
        /// Internal site name from the controller URL (`/manage/site/<name>`).
        #[serde(default = "default_unifi_site")]
        site: String,
        /// Local admin account on the controller.
        username: String,
        /// Password for that account.
        password: SecretValue,
    },
    /// HPE Networking Instant On cloud portal account.
    ///
    /// The endpoint is HPE's cloud, not a host on the network — bind this to the Instant On
    /// switch it reports on. Requires an account with **MFA disabled**; use a dedicated
    /// site account with the read-only Viewer role.
    #[schema(title = "InstantOnAccount")]
    InstantOnAccount {
        /// Portal account email address.
        username: String,
        /// Password for that account.
        password: SecretValue,
        /// Restrict the fetch to one site by name. Blank ⇒ every site the account can see.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
    },
    /// An SSH login with a password: who the daemon logs in as, and the host key it expects. A
    /// login does nothing on its own. A credential that runs over SSH (`SshScript`) names it as its
    /// `login_credential_id`.
    #[schema(title = "SshPassword")]
    SshPassword {
        /// Port `sshd` listens on (default 22).
        #[serde(default = "default_ssh_port")]
        port: u16,
        /// User the daemon logs in as.
        username: String,
        password: SecretValue,
        /// Require this host key (OpenSSH `SHA256:…` fingerprint). Blank ⇒ the daemon pins the
        /// first key it sees per address and port, and refuses a changed one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_key_fingerprint: Option<String>,
    },
    /// An SSH login with a private key (optionally passphrase-protected). A login like
    /// [`CredentialType::SshPassword`].
    #[schema(title = "SshKey")]
    SshKey {
        /// Port `sshd` listens on (default 22).
        #[serde(default = "default_ssh_port")]
        port: u16,
        /// User the daemon logs in as.
        username: String,
        private_key: SecretValue,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_secret_value"
        )]
        passphrase: Option<SecretValue>,
        /// Require this host key (OpenSSH `SHA256:…` fingerprint). Blank ⇒ trust on first use.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_key_fingerprint: Option<String>,
    },
    /// A script the daemon runs on the host over SSH, logged in with the credential's SSH login
    /// (`login_credential_id`). The script's stdout is one JSON object whose keys
    /// (`SshScriptField`) fill existing host and interface fields.
    #[schema(title = "SshScript")]
    SshScript {
        /// The scanned host's OS: decides how a host-file path is validated and the shell the
        /// script runs in.
        #[serde(default)]
        target_os: OsFamily,
        script: ScriptSource,
        /// How long the script may run before the daemon closes the channel, in seconds (default 60).
        #[serde(default = "default_ssh_timeout_seconds")]
        timeout_seconds: u32,
    },
    /// A libvirt/KVM host's domains, read with `virsh` over SSH, logged in with the credential's
    /// SSH login (`login_credential_id`). Each domain becomes a host under the hypervisor.
    #[schema(title = "Libvirt")]
    Libvirt {
        /// The connection URI `virsh` opens on the host (default `qemu:///system`).
        #[serde(default = "libvirt::default_libvirt_uri")]
        connection_uri: String,
    },
    /// Wake-on-LAN: the daemon wakes the assigned hosts by MAC before the sweep, so a host that
    /// sleeps between scans is awake to be discovered.
    #[schema(title = "WakeOnLan")]
    WakeOnLan {
        /// UDP port for the magic packet.
        #[serde(default = "default_wake_on_lan_port")]
        port: u16,
        /// How long to wait for the woken hosts to answer before the sweep starts.
        #[serde(default = "default_wake_on_lan_wait_seconds")]
        wait_seconds: u32,
        /// Send here instead of the target subnet's directed broadcast (router relay address, WoL
        /// relay device, or `255.255.255.255`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(value_type = Option<String>, example = "192.168.1.1")]
        broadcast_address: Option<std::net::IpAddr>,
        /// SecureOn password, six bytes written as a MAC address. Only for NICs that require one.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_secret_value"
        )]
        secure_on_password: Option<SecretValue>,
    },
    /// Proxmox VE API token. Any node's API answers for its whole cluster, so one credential on
    /// one node reports every node, VM and LXC container. Use a read-only token: the PVEAuditor
    /// role on `/`, plus guest-agent read access for VM addresses.
    #[schema(title = "ProxmoxApiToken")]
    ProxmoxApiToken {
        /// Proxmox VE API port (default 8006).
        #[serde(default = "default_proxmox_port")]
        port: u16,
        /// Token ID in `user@realm!tokenname` form, e.g. `scanopy@pve!discovery`.
        token_id: String,
        /// The token's secret (a UUID), shown once when the token is created.
        token_secret: SecretValue,
    },
}

/// Convert a stored `SecretValue` into a daemon-bound `ResolvableSecret`,
/// exposing inline secrets and passing through file paths.
fn secret_to_resolvable(secret: &SecretValue) -> ResolvableSecret {
    match secret {
        SecretValue::Inline { value } => ResolvableSecret::Value {
            value: value.expose_secret().to_string(),
        },
        SecretValue::FilePath { path } => ResolvableSecret::FilePath { path: path.clone() },
    }
}

/// Extract the inline string value of a secret, or `None` for file-path mode
/// or the redacted sentinel.
fn inline_secret(secret: &SecretValue) -> Option<String> {
    match secret {
        SecretValue::Inline { value } => {
            let v = value.expose_secret().to_string();
            (v != REDACTED_SECRET_SENTINEL).then_some(v)
        }
        SecretValue::FilePath { .. } => None,
    }
}

impl CredentialType {
    /// Merge redacted sentinel values from the existing credential.
    /// When the API response redacts secrets to "********" and the UI sends that back,
    /// this restores the original secret from the existing record.
    pub fn merge_redacted_secrets(&mut self, existing: &CredentialType) {
        match (self, existing) {
            (
                Self::SnmpCommunity { community },
                Self::SnmpCommunity {
                    community: existing_community,
                },
            ) => {
                if community.is_redacted_sentinel() {
                    *community = existing_community.clone();
                }
            }
            (
                Self::Gnmi { password, .. },
                Self::Gnmi {
                    password: existing_password,
                    ..
                },
            ) => {
                if password.is_redacted_sentinel() {
                    *password = existing_password.clone();
                }
            }
            (
                Self::SnmpV3 { security, .. },
                Self::SnmpV3 {
                    security: existing, ..
                },
            ) => {
                // By field id, so a secret kept across a level change (AuthPriv → AuthNoPriv
                // keeps the auth password) is restored, and one the old level never had is not.
                let existing = existing.secrets();
                for (field, secret) in security.secrets_mut() {
                    if secret.is_redacted_sentinel()
                        && let Some((_, old)) = existing.iter().find(|(id, _)| *id == field)
                    {
                        *secret = (*old).clone();
                    }
                }
            }
            (
                Self::DockerProxy { ssl_key, .. },
                Self::DockerProxy {
                    ssl_key: existing_key,
                    ..
                },
            )
            | (
                Self::PodmanProxy { ssl_key, .. },
                Self::PodmanProxy {
                    ssl_key: existing_key,
                    ..
                },
            ) => {
                if let Some(key) = ssl_key
                    && key.is_redacted_sentinel()
                {
                    *ssl_key = existing_key.clone();
                }
            }
            (
                Self::UnifiApiKey { api_key, .. },
                Self::UnifiApiKey {
                    api_key: existing_key,
                    ..
                },
            ) => {
                if api_key.is_redacted_sentinel() {
                    *api_key = existing_key.clone();
                }
            }
            (
                Self::UnifiLocalAdmin { password, .. },
                Self::UnifiLocalAdmin {
                    password: existing_password,
                    ..
                },
            )
            | (
                Self::InstantOnAccount { password, .. },
                Self::InstantOnAccount {
                    password: existing_password,
                    ..
                },
            ) => {
                if password.is_redacted_sentinel() {
                    *password = existing_password.clone();
                }
            }
            (
                Self::SshPassword { password, .. },
                Self::SshPassword {
                    password: existing_password,
                    ..
                },
            ) => {
                if password.is_redacted_sentinel() {
                    *password = existing_password.clone();
                }
            }
            (
                Self::SshKey {
                    private_key,
                    passphrase,
                    ..
                },
                Self::SshKey {
                    private_key: existing_key,
                    passphrase: existing_passphrase,
                    ..
                },
            ) => {
                if private_key.is_redacted_sentinel() {
                    *private_key = existing_key.clone();
                }
                if let Some(p) = passphrase
                    && p.is_redacted_sentinel()
                {
                    *passphrase = existing_passphrase.clone();
                }
            }
            (
                Self::WakeOnLan {
                    secure_on_password, ..
                },
                Self::WakeOnLan {
                    secure_on_password: existing_password,
                    ..
                },
            ) => {
                if let Some(p) = secure_on_password
                    && p.is_redacted_sentinel()
                {
                    *secure_on_password = existing_password.clone();
                }
            }
            (
                Self::ProxmoxApiToken { token_secret, .. },
                Self::ProxmoxApiToken {
                    token_secret: existing_secret,
                    ..
                },
            ) => {
                if token_secret.is_redacted_sentinel() {
                    *token_secret = existing_secret.clone();
                }
            }
            // Every remaining arm is "nothing to merge": either the variant holds no secret, or
            // the credential's type was changed in this edit so there is no prior secret of the
            // same shape to restore.
            //
            // Enumerated rather than wildcarded on purpose. This match is the only thing standing
            // between a redacted round-trip and destroying a stored secret — a `_ => {}` lets a
            // newly added variant compile clean and silently persist the literal "********",
            // which then fails every probe with the real secret already gone.
            (Self::SnmpCommunity { .. }, _)
            | (Self::SnmpV3 { .. }, _)
            | (Self::DockerProxy { .. }, _)
            | (Self::DockerSocket { .. }, _)
            | (Self::PodmanProxy { .. }, _)
            | (Self::PodmanSocket { .. }, _)
            | (Self::Gnmi { .. }, _)
            | (Self::UnifiApiKey { .. }, _)
            | (Self::UnifiLocalAdmin { .. }, _)
            | (Self::InstantOnAccount { .. }, _)
            | (Self::SshPassword { .. }, _)
            | (Self::SshKey { .. }, _)
            | (Self::SshScript { .. }, _)
            | (Self::Libvirt { .. }, _)
            | (Self::WakeOnLan { .. }, _)
            | (Self::ProxmoxApiToken { .. }, _) => {}
        }
    }

    pub fn credential_category(&self) -> CredentialCategory {
        CredentialTypeDiscriminants::from(self)
            .integration()
            .credential_category()
    }

    /// Where this credential type can be applied: the daemon's own host, specific
    /// hosts, and/or a whole site (broadcast).
    pub fn targets(&self) -> Vec<Target> {
        match self {
            // SNMP can target the daemon's own host too (a 127.0.0.1 IP-override),
            // specific hosts, or a whole site.
            Self::SnmpCommunity { .. } | Self::SnmpV3 { .. } => {
                vec![Target::DaemonHost, Target::Hosts, Target::Site]
            }
            // gNMI behaves like SNMP: broadcastable, and a device credential.
            Self::Gnmi { .. } => vec![Target::DaemonHost, Target::Hosts, Target::Site],
            // Docker/Podman proxy: on the daemon host (localhost proxy) or remote hosts.
            Self::DockerProxy { .. } | Self::PodmanProxy { .. } => {
                vec![Target::DaemonHost, Target::Hosts]
            }
            // Local socket: only the daemon's own host.
            Self::DockerSocket { .. } | Self::PodmanSocket { .. } => vec![Target::DaemonHost],
            // A controller is one specific endpoint: the daemon's own host (self-hosted
            // controller) or a named host. Deliberately NOT `Site` — a site target is
            // broadcast as the default credential for every IP in the subnet, which would
            // spray controller credentials at unrelated hosts.
            Self::UnifiApiKey { .. } | Self::UnifiLocalAdmin { .. } => {
                vec![Target::DaemonHost, Target::Hosts]
            }
            // Instant On has no on-network endpoint at all — the daemon talks to HPE's cloud. Bind
            // it to the switch it reports on: an IP binding names what a credential produces data
            // about, and this credential says nothing about the machine running the daemon, so
            // `DaemonHost` is wrong here even though it is right for a self-hosted controller.
            // Not `Site` either, for the same reason as UniFi.
            Self::InstantOnAccount { .. } => vec![Target::Hosts],
            // Like SNMP: the same account and script can serve a fleet, so a site assignment is a
            // reasonable way to apply it.
            Self::SshScript { .. } => vec![Target::Hosts, Target::Site],
            // Named KVM hosts only. A site assignment would try the login on every SSH host there.
            Self::Libvirt { .. } => vec![Target::Hosts],
            // A login runs nothing, so it is assigned nowhere: the credentials that use it are.
            Self::SshPassword { .. } | Self::SshKey { .. } => vec![],
            // Named hosts only. A site assignment would wake every device on the subnet the
            // server holds a MAC for, which nobody asking to wake a NAS intends.
            Self::WakeOnLan { .. } => vec![Target::Hosts],
            // One API endpoint per node, like a controller: a daemon running on a node, or a
            // named node. Not `Site`, for the same reason as UniFi.
            Self::ProxmoxApiToken { .. } => vec![Target::DaemonHost, Target::Hosts],
        }
    }

    /// Whether the user must provide any configuration (fields) for this type.
    /// Derived from `field_definitions()` — a type with no fields needs nothing.
    pub fn requires_config(&self) -> bool {
        !self.field_definitions().is_empty()
    }

    /// Minimum daemon version that can safely receive this credential type over the
    /// wire. Delegates to the discriminant's exhaustive declaration
    /// ([`CredentialTypeDiscriminants::last_unsupported_daemon_version`]).
    pub fn last_unsupported_daemon_version(&self) -> semver::Version {
        CredentialTypeDiscriminants::from(self).last_unsupported_daemon_version()
    }

    /// Whether this integration is a single service instance per host, so its
    /// access methods at a given target are mutually exclusive (e.g. a container
    /// runtime is reached by exactly one of socket/proxy). `false` for try-many
    /// auth integrations like SNMP (multiple credentials are attempted). All
    /// credential types of the same integration agree.
    pub fn single_endpoint_per_host(&self) -> bool {
        match self {
            Self::DockerProxy { .. }
            | Self::DockerSocket { .. }
            | Self::PodmanProxy { .. }
            | Self::PodmanSocket { .. }
            // One controller instance per host; API key and local admin are two ways in.
            | Self::UnifiApiKey { .. }
            | Self::UnifiLocalAdmin { .. }
            // One Instant On site reports a given switch, and there is one way to reach it.
            | Self::InstantOnAccount { .. }
            // One Proxmox VE API per node, with one way in.
            | Self::ProxmoxApiToken { .. } => true,
            Self::SnmpCommunity { .. } | Self::SnmpV3 { .. } => false,
            // Try-many like SNMP: two gNMI credentials (Arista on 6030, ArcOS on 9339) must be
            // broadcastable on one site, which `true` would forbid.
            Self::Gnmi { .. } => false,
            // Try-many: two SSH credentials (different accounts, different scripts) on one host
            // are both meaningful, and site-wide SSH must stay broadcastable.
            Self::SshScript { .. } => false,
            // Try-many like SSH: each URI is its own reading of the host.
            Self::Libvirt { .. } => false,
            // A login is never dispatched, so it meets no other credential on a host.
            Self::SshPassword { .. } | Self::SshKey { .. } => false,
            // Two WoL credentials on one host only send two packets; nothing to forbid.
            Self::WakeOnLan { .. } => false,
        }
    }

    /// Get the inline string value for a field by ID.
    /// Returns None for FilePath mode, None fields, or redacted sentinels.
    fn get_inline_value(&self, field_id: &str) -> Option<String> {
        match self {
            Self::SnmpCommunity { community } => match field_id {
                "community" => inline_secret(community),
                _ => None,
            },
            Self::SnmpV3 { security, .. } => security
                .secrets()
                .into_iter()
                .find(|(id, _)| *id == field_id)
                .and_then(|(_, secret)| inline_secret(secret)),
            Self::Gnmi { password, .. } => match field_id {
                "password" => inline_secret(password),
                _ => None,
            },
            Self::DockerProxy {
                ssl_cert,
                ssl_key,
                ssl_chain,
                ..
            }
            | Self::PodmanProxy {
                ssl_cert,
                ssl_key,
                ssl_chain,
                ..
            } => match field_id {
                "ssl_cert" => match ssl_cert.as_ref()? {
                    FileOrInline::Inline { value } => Some(value.clone()),
                    FileOrInline::FilePath { .. } => None,
                },
                "ssl_key" => inline_secret(ssl_key.as_ref()?),
                "ssl_chain" => match ssl_chain.as_ref()? {
                    FileOrInline::Inline { value } => Some(value.clone()),
                    FileOrInline::FilePath { .. } => None,
                },
                _ => None,
            },
            Self::UnifiApiKey { api_key, .. } => match field_id {
                "api_key" => inline_secret(api_key),
                _ => None,
            },
            Self::UnifiLocalAdmin { password, .. } | Self::InstantOnAccount { password, .. } => {
                match field_id {
                    "password" => inline_secret(password),
                    _ => None,
                }
            }
            Self::SshPassword { password, .. } => match field_id {
                "password" => inline_secret(password),
                _ => None,
            },
            Self::SshKey {
                private_key,
                passphrase,
                ..
            } => match field_id {
                "private_key" => inline_secret(private_key),
                "passphrase" => inline_secret(passphrase.as_ref()?),
                _ => None,
            },
            Self::WakeOnLan {
                secure_on_password, ..
            } => match field_id {
                "secure_on_password" => inline_secret(secure_on_password.as_ref()?),
                _ => None,
            },
            Self::ProxmoxApiToken {
                token_id,
                token_secret,
                ..
            } => match field_id {
                "token_id" => Some(token_id.clone()),
                "token_secret" => inline_secret(token_secret),
                _ => None,
            },
            Self::DockerSocket { .. }
            | Self::PodmanSocket { .. }
            | Self::SshScript { .. }
            | Self::Libvirt { .. } => None,
        }
    }

    /// Every path this credential names, by field. Exhaustive with no wildcard: a new path-bearing
    /// field cannot compile without saying which machine its path is on, so it cannot skip
    /// [`Self::validate_paths`].
    pub fn paths(&self) -> Vec<(&'static str, CredentialPath<'_>)> {
        fn secret<'a>(
            field: &'static str,
            s: &'a SecretValue,
        ) -> Option<(&'static str, CredentialPath<'a>)> {
            match s {
                SecretValue::FilePath { path } => Some((field, CredentialPath::Daemon(path))),
                SecretValue::Inline { .. } => None,
            }
        }
        fn value<'a>(
            field: &'static str,
            v: &'a FileOrInline,
        ) -> Option<(&'static str, CredentialPath<'a>)> {
            match v {
                FileOrInline::FilePath { path } => Some((field, CredentialPath::Daemon(path))),
                FileOrInline::Inline { .. } => None,
            }
        }
        fn script(
            s: &ScriptSource,
            target_os: OsFamily,
        ) -> Option<(&'static str, CredentialPath<'_>)> {
            match s {
                ScriptSource::HostFile { path } => {
                    Some(("script", CredentialPath::Host(path, target_os)))
                }
                ScriptSource::DaemonFile { path } => Some(("script", CredentialPath::Daemon(path))),
                ScriptSource::Inline { .. } => None,
            }
        }
        let paths: Vec<Option<(&'static str, CredentialPath<'_>)>> = match self {
            Self::SnmpCommunity { community } => {
                vec![secret("community", community)]
            }
            Self::SnmpV3 { security, .. } => security
                .secrets()
                .into_iter()
                .map(|(field, s)| secret(field, s))
                .collect(),
            Self::Gnmi { password, .. }
            | Self::UnifiLocalAdmin { password, .. }
            | Self::InstantOnAccount { password, .. } => vec![secret("password", password)],
            Self::UnifiApiKey { api_key, .. } => vec![secret("api_key", api_key)],
            Self::DockerProxy {
                ssl_cert,
                ssl_key,
                ssl_chain,
                ..
            }
            | Self::PodmanProxy {
                ssl_cert,
                ssl_key,
                ssl_chain,
                ..
            } => vec![
                ssl_cert.as_ref().and_then(|v| value("ssl_cert", v)),
                ssl_key.as_ref().and_then(|s| secret("ssl_key", s)),
                ssl_chain.as_ref().and_then(|v| value("ssl_chain", v)),
            ],
            Self::DockerSocket { socket_path } | Self::PodmanSocket { socket_path } => {
                vec![
                    socket_path
                        .as_ref()
                        .filter(|s| !s.is_blank())
                        .map(|s| ("socket_path", CredentialPath::Socket(s))),
                ]
            }
            Self::SshPassword { password, .. } => vec![secret("password", password)],
            Self::SshKey {
                private_key,
                passphrase,
                ..
            } => vec![
                secret("private_key", private_key),
                passphrase.as_ref().and_then(|s| secret("passphrase", s)),
            ],
            Self::SshScript {
                script: source,
                target_os,
                ..
            } => vec![script(source, *target_os)],
            Self::Libvirt { .. } => vec![],
            Self::WakeOnLan {
                secure_on_password, ..
            } => vec![
                secure_on_password
                    .as_ref()
                    .and_then(|s| secret("secure_on_password", s)),
            ],
            Self::ProxmoxApiToken { token_secret, .. } => {
                vec![secret("token_secret", token_secret)]
            }
        };
        paths.into_iter().flatten().collect()
    }

    /// Whether anything in this credential is read on the daemon: a file or a socket. Exactly the
    /// credentials whose `daemon_os` means something.
    pub fn reads_daemon_paths(&self) -> bool {
        self.paths()
            .iter()
            .any(|(_, p)| matches!(p, CredentialPath::Daemon(_) | CredentialPath::Socket(_)))
    }

    /// Check every path for the OS of the machine that holds it: daemon-side paths for the
    /// credential's `daemon_os`, an SSH host file for its `target_os`.
    pub fn validate_paths(&self, daemon_os: OsFamily) -> Result<(), Error> {
        let definitions = self.field_definitions();
        let definition = |field: &str| definitions.iter().find(|d| d.id == field);
        for (field, path) in self.paths() {
            match path {
                CredentialPath::Daemon(p) => p.validate(
                    field,
                    definition(field)
                        .and_then(|d| d.file_name)
                        .unwrap_or("file"),
                    daemon_os,
                )?,
                CredentialPath::Socket(s) => s.validate(field, daemon_os)?,
                // The example is the field's own placeholder for the scanned host's OS.
                CredentialPath::Host(p, target_os) => {
                    let example = definition(field)
                        .map(|d| {
                            d.placeholder_by
                                .unwrap_or_default()
                                .iter()
                                .find(|by| by.value == <&str>::from(target_os))
                                .map(|by| by.placeholder)
                                .or(d.placeholder)
                                .unwrap_or_default()
                        })
                        .unwrap_or_default();
                    p.validate(field, example, target_os)?
                }
            }
        }
        Ok(())
    }

    /// Validate inline field values using field_definitions() metadata.
    /// Skips FilePath values (validated on daemon after read), redacted sentinels,
    /// and empty optionals.
    pub fn validate(&self) -> Result<(), Error> {
        for field in self.field_definitions() {
            if let Some(fmt) = &field.inline_format
                && let Some(value) = self.get_inline_value(field.id)
            {
                fmt.validate(&value, field.label)?;
            }
        }
        Ok(())
    }

    /// Returns the ServiceDefinition this credential type integrates with.
    /// Every credential type maps to exactly one service — used for logo display,
    /// metadata enrichment, and Phase 2 integration dispatch.
    pub fn associated_service(&self) -> Box<dyn ServiceDefinition> {
        CredentialTypeDiscriminants::from(self)
            .integration()
            .service()
    }

    /// Convert to wire format payload for daemon transmission. `login` is the credential its
    /// `login_credential_id` names, for a type that runs over a login (`SshScript`).
    ///
    /// `None` for a login itself, which is never dispatched, and for a credential whose login is
    /// missing or is not one. No wildcard match — compiler forces update when new variants added.
    pub fn to_query_payload(
        &self,
        login: Option<&CredentialType>,
    ) -> Option<CredentialQueryPayload> {
        use crate::server::credentials::r#impl::mapping::{
            GnmiQueryCredential, SnmpQueryCredential, SnmpV3Params,
        };
        Some(match self {
            // V2c on the wire for every daemon. From 0.19.1 the daemon also tries v1 on each port;
            // an older one tries v2c only.
            CredentialType::SnmpCommunity { community } => {
                CredentialQueryPayload::Snmp(SnmpQueryCredential {
                    version: SnmpVersion::V2c,
                    community: secret_to_resolvable(community),
                    v3: None,
                })
            }
            CredentialType::SnmpV3 {
                security_name,
                security,
                context_name,
            } => CredentialQueryPayload::Snmp(SnmpQueryCredential {
                version: SnmpVersion::V3,
                community: ResolvableSecret::Value {
                    value: String::new(),
                },
                v3: Some(SnmpV3Params {
                    security_name: security_name.clone(),
                    security: security.map_secrets(secret_to_resolvable),
                    context_name: context_name.clone(),
                }),
            }),
            CredentialType::Gnmi {
                port,
                username,
                password,
                tls,
                skip_verify,
            } => CredentialQueryPayload::Gnmi(GnmiQueryCredential {
                port: *port,
                username: username.clone(),
                password: secret_to_resolvable(password),
                tls: *tls,
                skip_verify: *skip_verify,
            }),
            CredentialType::DockerProxy {
                port,
                path,
                ssl_cert,
                ssl_key,
                ssl_chain,
            } => CredentialQueryPayload::DockerProxy(container_proxy_query(
                *port, path, ssl_cert, ssl_key, ssl_chain,
            )),
            CredentialType::DockerSocket { socket_path } => {
                CredentialQueryPayload::DockerSocket(ContainerSocketQueryCredential {
                    socket_path: socket_path.clone(),
                })
            }
            CredentialType::PodmanProxy {
                port,
                path,
                ssl_cert,
                ssl_key,
                ssl_chain,
            } => CredentialQueryPayload::PodmanProxy(container_proxy_query(
                *port, path, ssl_cert, ssl_key, ssl_chain,
            )),
            CredentialType::PodmanSocket { socket_path } => {
                CredentialQueryPayload::PodmanSocket(ContainerSocketQueryCredential {
                    socket_path: socket_path.clone(),
                })
            }
            // Both UniFi transports collapse to one wire payload — same endpoint, same site,
            // only the auth material differs.
            CredentialType::UnifiApiKey {
                port,
                site,
                api_key,
            } => CredentialQueryPayload::UnifiController(UnifiQueryCredential {
                port: *port,
                site: site.clone(),
                auth: UnifiAuth::ApiKey {
                    api_key: secret_to_resolvable(api_key),
                },
            }),
            CredentialType::UnifiLocalAdmin {
                port,
                site,
                username,
                password,
            } => CredentialQueryPayload::UnifiController(UnifiQueryCredential {
                port: *port,
                site: site.clone(),
                auth: UnifiAuth::LocalAdmin {
                    username: username.clone(),
                    password: secret_to_resolvable(password),
                },
            }),
            CredentialType::InstantOnAccount {
                username,
                password,
                site,
            } => CredentialQueryPayload::InstantOn(InstantOnQueryCredential {
                username: username.clone(),
                password: secret_to_resolvable(password),
                // A blank site field means "every site", so normalise it to None rather than
                // sending an empty string the client would then have to treat as a wildcard.
                site: site.as_ref().filter(|s| !s.trim().is_empty()).cloned(),
            }),
            // A login runs nothing; the credentials that name it carry it.
            CredentialType::SshPassword { .. } | CredentialType::SshKey { .. } => return None,
            CredentialType::SshScript {
                target_os,
                script,
                timeout_seconds,
            } => CredentialQueryPayload::Ssh(SshQueryCredential {
                login: login?.ssh_login()?,
                script: script.clone(),
                target_os: *target_os,
                timeout_seconds: *timeout_seconds,
            }),
            CredentialType::Libvirt { connection_uri } => {
                CredentialQueryPayload::Libvirt(libvirt::LibvirtQueryCredential {
                    login: login?.ssh_login()?,
                    connection_uri: connection_uri.trim().to_string(),
                })
            }
            CredentialType::WakeOnLan {
                port,
                wait_seconds,
                broadcast_address,
                secure_on_password,
            } => CredentialQueryPayload::WakeOnLan(WakeOnLanQueryCredential {
                port: *port,
                wait_seconds: *wait_seconds,
                broadcast_address: *broadcast_address,
                secure_on_password: secure_on_password.as_ref().map(secret_to_resolvable),
            }),
            CredentialType::ProxmoxApiToken {
                port,
                token_id,
                token_secret,
            } => CredentialQueryPayload::Proxmox(ProxmoxQueryCredential {
                port: *port,
                token_id: token_id.trim().to_string(),
                token_secret: secret_to_resolvable(token_secret),
            }),
        })
    }

    /// What an SSH login hands the credentials that run over it, in wire form. `None` for any
    /// other type.
    pub fn ssh_login(&self) -> Option<SshLogin> {
        match self {
            CredentialType::SshPassword {
                port,
                username,
                password,
                host_key_fingerprint,
            } => Some(SshLogin {
                port: *port,
                username: username.clone(),
                auth: SshAuth::Password {
                    password: secret_to_resolvable(password),
                },
                host_key_fingerprint: non_blank(host_key_fingerprint),
            }),
            CredentialType::SshKey {
                port,
                username,
                private_key,
                passphrase,
                host_key_fingerprint,
            } => Some(SshLogin {
                port: *port,
                username: username.clone(),
                auth: SshAuth::PrivateKey {
                    private_key: secret_to_resolvable(private_key),
                    passphrase: passphrase.as_ref().map(secret_to_resolvable),
                },
                host_key_fingerprint: non_blank(host_key_fingerprint),
            }),
            _ => None,
        }
    }
}

/// A blank optional text field means "not set"; normalise it to `None` so the daemon never has to
/// treat an empty string as a wildcard.
fn non_blank(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Build a container-runtime proxy query credential from the shared
/// proxy fields (Docker and Podman use the same Docker-compatible shape).
fn container_proxy_query(
    port: u16,
    path: &Option<String>,
    ssl_cert: &Option<FileOrInline>,
    ssl_key: &Option<SecretValue>,
    ssl_chain: &Option<FileOrInline>,
) -> ContainerProxyQueryCredential {
    let file_or_inline = |f: &FileOrInline| match f {
        FileOrInline::Inline { value } => ResolvableValue::Value {
            value: value.clone(),
        },
        FileOrInline::FilePath { path } => ResolvableValue::FilePath { path: path.clone() },
    };
    ContainerProxyQueryCredential {
        port,
        path: path.clone(),
        ssl_cert: ssl_cert.as_ref().map(&file_or_inline),
        ssl_key: ssl_key.as_ref().map(secret_to_resolvable),
        ssl_chain: ssl_chain.as_ref().map(&file_or_inline),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::credentials::r#impl::mapping::CredentialQueryPayload;
    use crate::server::shared::types::Stability;
    use crate::server::shared::types::field_definition::FieldType;
    use secrecy::SecretString;
    use std::collections::HashMap;
    use strum::IntoEnumIterator;

    /// `single_endpoint_per_host()` is an integration-level property expressed
    /// per credential type, so every credential type sharing an `associated_service`
    /// must agree — otherwise the integration's exclusivity rule is incoherent.
    #[test]
    fn single_endpoint_per_host_agrees_within_integration() {
        let mut by_service: HashMap<&'static str, bool> = HashMap::new();
        for disc in CredentialTypeDiscriminants::iter() {
            let ct = disc.to_credential_type();
            let service = ct.associated_service().name();
            let value = ct.single_endpoint_per_host();
            match by_service.get(service) {
                Some(&existing) => assert_eq!(
                    existing, value,
                    "credential types for integration '{service}' disagree on single_endpoint_per_host",
                ),
                None => {
                    by_service.insert(service, value);
                }
            }
        }
    }

    fn snmp_cred(community: &str) -> CredentialType {
        CredentialType::SnmpCommunity {
            community: SecretValue::Inline {
                value: SecretString::from(community.to_string()),
            },
        }
    }

    fn inline(value: &str) -> SecretValue {
        SecretValue::Inline {
            value: SecretString::from(value.to_string()),
        }
    }

    fn snmpv3_cred(auth_pw: &str, priv_pw: &str) -> CredentialType {
        CredentialType::SnmpV3 {
            security_name: "snmp-user".to_string(),
            security: SnmpV3Security::AuthPriv {
                auth_protocol: SnmpV3AuthProtocol::Sha256,
                auth_password: inline(auth_pw),
                priv_protocol: SnmpV3PrivProtocol::Aes128,
                priv_password: inline(priv_pw),
            },
            context_name: Some("ctx-1".to_string()),
        }
    }

    /// The exposed (auth, priv) passwords of an inline AuthPriv v3 credential.
    fn auth_priv_passwords(credential: &CredentialType) -> (String, String) {
        match credential {
            CredentialType::SnmpV3 {
                security:
                    SnmpV3Security::AuthPriv {
                        auth_password: SecretValue::Inline { value: a },
                        priv_password: SecretValue::Inline { value: p },
                        ..
                    },
                ..
            } => (a.expose_secret().to_string(), p.expose_secret().to_string()),
            other => panic!("expected an inline AuthPriv SnmpV3 credential, got {other:?}"),
        }
    }

    fn docker_cred(ssl_key: Option<&str>) -> CredentialType {
        CredentialType::DockerProxy {
            port: 2376,
            path: None,
            ssl_cert: None,
            ssl_key: ssl_key.map(|k| SecretValue::Inline {
                value: SecretString::from(k.to_string()),
            }),
            ssl_chain: None,
        }
    }

    #[test]
    fn merge_redacted_secrets_preserves_original_when_sentinel_sent() {
        let existing = snmp_cred("my-secret-community");
        let mut updated = snmp_cred(REDACTED_SECRET_SENTINEL);
        updated.merge_redacted_secrets(&existing);

        if let CredentialType::SnmpCommunity { community } = &updated {
            if let SecretValue::Inline { value } = community {
                assert_eq!(value.expose_secret(), "my-secret-community");
            } else {
                panic!("Expected Inline secret");
            }
        } else {
            panic!("Expected Snmp variant");
        }
    }

    /// Each path is checked against the OS of the machine that holds it: the key against the
    /// credential's daemon OS, the host-file script against its target OS. A `~` path fails the
    /// same way the GH test report's password file did, at save rather than at scan time.
    #[test]
    fn paths_are_validated_for_the_machine_that_holds_them() {
        use crate::server::credentials::r#impl::base::CredentialBase;
        let file = |p: &str| SecretValue::FilePath { path: p.into() };
        // The key is the login's, read on the daemon; the script is its SSH script's, run on the
        // host. Both are saved with the same daemon OS.
        let ssh = |key: &str, script: &str, target_os| {
            (
                CredentialType::SshKey {
                    port: 22,
                    username: "scanopy".into(),
                    private_key: file(key),
                    passphrase: None,
                    host_key_fingerprint: None,
                },
                CredentialType::SshScript {
                    script: ScriptSource::HostFile {
                        path: script.into(),
                    },
                    target_os,
                    timeout_seconds: 60,
                },
            )
        };
        let check = |(login, script): (CredentialType, CredentialType), daemon_os: OsFamily| {
            let base = |credential_type| CredentialBase {
                credential_type,
                daemon_os: Some(daemon_os),
                ..Default::default()
            };
            base(login)
                .validate_settings()
                .and(base(script).validate_settings())
        };

        // A Linux daemon reading a key, running a script on a Windows host.
        assert!(
            check(
                ssh("/etc/scanopy/key", r"C:\Scanopy\inv.ps1", OsFamily::Windows),
                OsFamily::Unix
            )
            .is_ok()
        );
        // A Windows daemon reading a key, running a script on a Linux host.
        assert!(
            check(
                ssh(
                    r"C:\ProgramData\Scanopy\key",
                    "/usr/local/bin/inv",
                    OsFamily::Unix
                ),
                OsFamily::Windows
            )
            .is_ok()
        );
        assert!(
            check(
                ssh("~/.ssh/key", "/usr/local/bin/inv", OsFamily::Unix),
                OsFamily::Unix
            )
            .is_err()
        );
        assert!(
            check(
                ssh(r"C:\key", "/usr/local/bin/inv", OsFamily::Unix),
                OsFamily::Unix
            )
            .is_err()
        );
        assert!(
            check(
                ssh("/etc/key", "/usr/local/bin/inv", OsFamily::Windows),
                OsFamily::Unix
            )
            .is_err()
        );
        assert!(
            CredentialBase {
                credential_type: CredentialType::DockerSocket {
                    socket_path: Some(r"\\.\pipe\docker_engine".into()),
                },
                daemon_os: Some(OsFamily::Unix),
                ..Default::default()
            }
            .validate_settings()
            .is_err()
        );
    }

    /// An SSH key login carries two secrets, one optional. Editing its other fields must not
    /// destroy either, and an edit that sets the passphrase must keep the new value.
    #[test]
    fn merge_redacted_secrets_restores_ssh_key_and_passphrase_independently() {
        let inline = |v: &str| SecretValue::Inline {
            value: secrecy::SecretString::from(v.to_string()),
        };
        let ssh_key = |key: &str, passphrase: Option<&str>| CredentialType::SshKey {
            port: 22,
            username: "scanopy".into(),
            private_key: inline(key),
            passphrase: passphrase.map(inline),
            host_key_fingerprint: None,
        };
        let secrets = |ct: &CredentialType| match ct {
            CredentialType::SshKey {
                private_key,
                passphrase,
                ..
            } => (
                inline_secret(private_key),
                passphrase.as_ref().and_then(inline_secret),
            ),
            _ => panic!("Expected SshKey"),
        };
        let existing = ssh_key("KEY", Some("PASS"));

        let mut both_redacted = ssh_key(REDACTED_SECRET_SENTINEL, Some(REDACTED_SECRET_SENTINEL));
        both_redacted.merge_redacted_secrets(&existing);
        assert_eq!(
            secrets(&both_redacted),
            (Some("KEY".into()), Some("PASS".into()))
        );

        let mut new_passphrase = ssh_key(REDACTED_SECRET_SENTINEL, Some("NEW"));
        new_passphrase.merge_redacted_secrets(&existing);
        assert_eq!(
            secrets(&new_passphrase),
            (Some("KEY".into()), Some("NEW".into()))
        );
    }

    #[test]
    fn merge_redacted_secrets_allows_actual_value_changes() {
        let existing = snmp_cred("old-community");
        let mut updated = snmp_cred("new-community");
        updated.merge_redacted_secrets(&existing);

        if let CredentialType::SnmpCommunity { community } = &updated {
            if let SecretValue::Inline { value } = community {
                assert_eq!(value.expose_secret(), "new-community");
            } else {
                panic!("Expected Inline secret");
            }
        } else {
            panic!("Expected Snmp variant");
        }
    }

    #[test]
    fn merge_redacted_secrets_handles_type_mismatch() {
        let existing = snmp_cred("secret");
        let mut updated = docker_cred(Some("new-key"));
        // Should be a no-op — types don't match
        updated.merge_redacted_secrets(&existing);

        if let CredentialType::DockerProxy { ssl_key, .. } = &updated {
            if let Some(SecretValue::Inline { value }) = ssl_key {
                assert_eq!(value.expose_secret(), "new-key");
            } else {
                panic!("Expected Some(Inline)");
            }
        } else {
            panic!("Expected DockerProxy variant");
        }
    }

    #[test]
    fn merge_redacted_secrets_handles_docker_ssl_key() {
        let existing = docker_cred(Some("original-key"));
        let mut updated = docker_cred(Some(REDACTED_SECRET_SENTINEL));
        updated.merge_redacted_secrets(&existing);

        if let CredentialType::DockerProxy { ssl_key, .. } = &updated {
            if let Some(SecretValue::Inline { value }) = ssl_key {
                assert_eq!(value.expose_secret(), "original-key");
            } else {
                panic!("Expected Some(Inline)");
            }
        } else {
            panic!("Expected DockerProxy variant");
        }
    }

    /// Both UniFi transports carry a secret, and the redacted round-trip is the one thing the
    /// compiler cannot check for them: without an arm here the edit would silently persist the
    /// literal "********" and destroy the stored credential.
    #[test]
    fn merge_redacted_secrets_preserves_both_unifi_transports() {
        let mut updated = CredentialType::UnifiApiKey {
            port: 443,
            site: "default".to_string(),
            api_key: SecretValue::Inline {
                value: SecretString::from(REDACTED_SECRET_SENTINEL.to_string()),
            },
        };
        updated.merge_redacted_secrets(&CredentialType::UnifiApiKey {
            port: 443,
            site: "default".to_string(),
            api_key: SecretValue::Inline {
                value: SecretString::from("real-api-key".to_string()),
            },
        });
        match &updated {
            CredentialType::UnifiApiKey {
                api_key: SecretValue::Inline { value },
                ..
            } => assert_eq!(value.expose_secret(), "real-api-key"),
            _ => panic!("Expected UnifiApiKey with an inline key"),
        }

        let mut updated = CredentialType::UnifiLocalAdmin {
            port: 8443,
            site: "default".to_string(),
            username: "scanopy".to_string(),
            password: SecretValue::Inline {
                value: SecretString::from(REDACTED_SECRET_SENTINEL.to_string()),
            },
        };
        updated.merge_redacted_secrets(&CredentialType::UnifiLocalAdmin {
            port: 8443,
            site: "default".to_string(),
            username: "scanopy".to_string(),
            password: SecretValue::Inline {
                value: SecretString::from("real-password".to_string()),
            },
        });
        match &updated {
            CredentialType::UnifiLocalAdmin {
                password: SecretValue::Inline { value },
                ..
            } => assert_eq!(value.expose_secret(), "real-password"),
            _ => panic!("Expected UnifiLocalAdmin with an inline password"),
        }
    }

    #[test]
    fn is_redacted_sentinel_detects_sentinel() {
        let sentinel = SecretValue::Inline {
            value: SecretString::from(REDACTED_SECRET_SENTINEL.to_string()),
        };
        assert!(sentinel.is_redacted_sentinel());

        let real = SecretValue::Inline {
            value: SecretString::from("real-secret".to_string()),
        };
        assert!(!real.is_redacted_sentinel());

        let filepath = SecretValue::FilePath {
            path: REDACTED_SECRET_SENTINEL.into(),
        };
        assert!(!filepath.is_redacted_sentinel());
    }

    #[test]
    fn merge_redacted_secrets_snmpv3_preserves_both_passwords_when_sentinel() {
        let existing = snmpv3_cred("auth-real", "priv-real");
        let mut updated = snmpv3_cred(REDACTED_SECRET_SENTINEL, REDACTED_SECRET_SENTINEL);
        updated.merge_redacted_secrets(&existing);
        assert_eq!(
            auth_priv_passwords(&updated),
            ("auth-real".to_string(), "priv-real".to_string())
        );
    }

    #[test]
    fn merge_redacted_secrets_snmpv3_independent_per_password() {
        // Only the priv password is the sentinel — auth must keep its new value.
        let existing = snmpv3_cred("auth-real", "priv-real");
        let mut updated = snmpv3_cred("auth-new", REDACTED_SECRET_SENTINEL);
        updated.merge_redacted_secrets(&existing);
        assert_eq!(
            auth_priv_passwords(&updated),
            ("auth-new".to_string(), "priv-real".to_string())
        );
    }

    #[test]
    fn to_query_payload_community_sets_version_and_community() {
        match snmp_cred("comm").to_query_payload(None).unwrap() {
            CredentialQueryPayload::Snmp(s) => {
                assert_eq!(s.version, SnmpVersion::V2c);
                assert!(s.v3.is_none());
                assert_eq!(
                    s.community,
                    ResolvableSecret::Value {
                        value: "comm".to_string()
                    }
                );
            }
            _ => panic!("expected Snmp payload"),
        }
    }

    #[test]
    fn to_query_payload_snmpv3_populates_usm_params() {
        match snmpv3_cred("auth-pw", "priv-pw")
            .to_query_payload(None)
            .unwrap()
        {
            CredentialQueryPayload::Snmp(s) => {
                assert_eq!(s.version, SnmpVersion::V3);
                let v3 = s.v3.expect("v3 params present");
                assert_eq!(v3.security_name, "snmp-user");
                assert_eq!(v3.context_name.as_deref(), Some("ctx-1"));
                let value = |v: &str| ResolvableSecret::Value {
                    value: v.to_string(),
                };
                assert_eq!(
                    v3.security,
                    SnmpV3Security::AuthPriv {
                        auth_protocol: SnmpV3AuthProtocol::Sha256,
                        auth_password: value("auth-pw"),
                        priv_protocol: SnmpV3PrivProtocol::Aes128,
                        priv_password: value("priv-pw"),
                    }
                );
            }
            _ => panic!("expected Snmp payload"),
        }
    }

    #[test]
    fn snmpv3_default_serialization_redacts_passwords() {
        // The default Serialize impl (API responses) must never leak secrets.
        let json = serde_json::to_string(&snmpv3_cred("super-secret-auth", "super-secret-priv"))
            .expect("serialize");
        assert!(!json.contains("super-secret-auth"));
        assert!(!json.contains("super-secret-priv"));
        assert!(json.contains(REDACTED_SECRET_SENTINEL));
    }

    #[test]
    fn snmpv3_storage_serialization_exposes_passwords() {
        // Under an ExposeSecretsGuard (the DB-write path), secrets are exposed.
        let cred = snmpv3_cred("auth-xyz-plain", "priv-xyz-plain");
        let json = {
            let _expose = ExposeSecretsGuard::new();
            serde_json::to_string(&cred).expect("serialize")
        };
        assert!(json.contains("auth-xyz-plain"));
        assert!(json.contains("priv-xyz-plain"));
    }

    #[test]
    fn secret_exposure_resets_after_guard_drops() {
        // After the guard scope, serialization must redact again — the storage
        // exposure must not leak into subsequent default serializations.
        let cred = snmpv3_cred("leak-check-auth", "leak-check-priv");
        {
            let _expose = ExposeSecretsGuard::new();
            let _ = serde_json::to_string(&cred);
        }
        let json = serde_json::to_string(&cred).expect("serialize");
        assert!(!json.contains("leak-check-auth"));
        assert!(json.contains(REDACTED_SECRET_SENTINEL));
    }

    #[test]
    fn snmpv3_query_payload_debug_redacts_passwords() {
        let payload = snmpv3_cred("auth-dbg", "priv-dbg")
            .to_query_payload(None)
            .unwrap();
        let dbg = format!("{:?}", payload);
        assert!(!dbg.contains("auth-dbg"));
        assert!(!dbg.contains("priv-dbg"));
    }

    fn podman_cred(ssl_key: Option<&str>) -> CredentialType {
        CredentialType::PodmanProxy {
            port: 2376,
            path: None,
            ssl_cert: None,
            ssl_key: ssl_key.map(|k| SecretValue::Inline {
                value: SecretString::from(k.to_string()),
            }),
            ssl_chain: None,
        }
    }

    #[test]
    fn podman_proxy_to_query_payload_round_trips() {
        match podman_cred(Some("podman-key"))
            .to_query_payload(None)
            .unwrap()
        {
            CredentialQueryPayload::PodmanProxy(p) => {
                assert_eq!(p.port, 2376);
                assert!(matches!(
                    p.ssl_key,
                    Some(ResolvableSecret::Value { value }) if value == "podman-key"
                ));
            }
            other => panic!("expected PodmanProxy payload, got {other:?}"),
        }
    }

    #[test]
    fn podman_socket_to_query_payload() {
        assert!(matches!(
            CredentialType::PodmanSocket { socket_path: None }
                .to_query_payload(None)
                .unwrap(),
            CredentialQueryPayload::PodmanSocket(_)
        ));
    }

    #[test]
    fn podman_proxy_associates_podman_service() {
        assert_eq!(podman_cred(None).associated_service().name(), "Podman");
        assert_eq!(
            CredentialType::PodmanSocket { socket_path: None }
                .associated_service()
                .name(),
            "Podman"
        );
    }

    #[test]
    fn podman_proxy_exposes_proxy_fields() {
        // Same shape as Docker proxy: port, path, and three TLS fields.
        let fields = podman_cred(None).field_definitions();
        let ids: Vec<&str> = fields.iter().map(|f| f.id).collect();
        assert_eq!(
            ids,
            vec!["port", "path", "ssl_cert", "ssl_key", "ssl_chain"]
        );
        // Socket types expose a single optional, non-secret socket_path field (repointable) and
        // target only the daemon host — the property the UI derives in place of the old
        // `is_local_auto` flag.
        let socket_fields = CredentialType::PodmanSocket { socket_path: None }.field_definitions();
        assert_eq!(socket_fields.len(), 1);
        assert_eq!(socket_fields[0].id, "socket_path");
        assert!(socket_fields[0].optional && !socket_fields[0].secret);
        assert_eq!(
            CredentialType::PodmanSocket { socket_path: None }.targets(),
            vec![Target::DaemonHost]
        );
    }

    #[test]
    fn storage_serialization_tag_round_trips_for_every_variant() {
        // The stored form is the credential's own derived serialization (under an
        // exposure guard). This guards that every variant's "type" tag round-trips
        // through Deserialize — so storage can't silently desync from how it reads.
        for disc in CredentialTypeDiscriminants::iter() {
            let ct = disc.to_credential_type();
            let json = {
                let _expose = ExposeSecretsGuard::new();
                serde_json::to_string(&ct).expect("serialize")
            };
            let back: CredentialType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(
                CredentialTypeDiscriminants::from(&back),
                disc,
                "storage tag did not round-trip for {disc:?}: {json}"
            );
        }
    }

    #[test]
    fn podman_proxy_merge_redacted_ssl_key() {
        let existing = podman_cred(Some("original-key"));
        let mut updated = podman_cred(Some(REDACTED_SECRET_SENTINEL));
        updated.merge_redacted_secrets(&existing);
        match &updated {
            CredentialType::PodmanProxy { ssl_key, .. } => {
                assert!(matches!(
                    ssl_key,
                    Some(SecretValue::Inline { value }) if value.expose_secret() == "original-key"
                ));
            }
            _ => panic!("expected PodmanProxy variant"),
        }
    }

    /// The SNMP-sim seed SQL (`make snmp-seed-credentials`) writes `credential_type` JSONB
    /// straight into the table, bypassing the API and therefore bypassing serde on the way in.
    ///
    /// It is generated from this very enum, so the *shape* is safe by construction — but the
    /// generator re-writes the secret fields by hand, because a plain serialize redacts them and
    /// would seed credentials that authenticate against nothing. That hand-patching is what this
    /// checks: the literals it emits must still read back as a `CredentialType`. A hand-written
    /// credential carrying a bare `community` string already failed at credential-load time once
    /// (GH #611), and that is the failure this keeps out.
    #[test]
    fn seeded_snmp_credential_json_deserializes() {
        use crate::daemon::discovery::integration::snmp::sim::{emit, lab};

        let sql = emit::credentials_sql(&lab());

        // The JSONB literals are the single-quoted strings holding an object.
        let literals: Vec<&str> = sql
            .split('\'')
            .filter(|chunk| chunk.trim_start().starts_with('{'))
            .collect();

        assert!(
            !literals.is_empty(),
            "the seed emitted no credential JSON at all"
        );

        let mut seen = std::collections::HashSet::new();
        for literal in &literals {
            let parsed: CredentialType = serde_json::from_str(literal).unwrap_or_else(|e| {
                panic!("seeded credential is not a CredentialType: {e}\n{literal}")
            });
            assert!(
                !literal.to_string().contains("REDACTED"),
                "a redacted secret would seed a credential that authenticates against nothing"
            );
            seen.insert(CredentialTypeDiscriminants::from(&parsed));
        }

        // The sim deliberately spreads devices across community and v3 credentials so a scan
        // exercises each negotiation path; losing one silently narrows what the env tests.
        for expected in [
            CredentialTypeDiscriminants::SnmpCommunity,
            CredentialTypeDiscriminants::SnmpV3,
        ] {
            assert!(
                seen.contains(&expected),
                "the sim lost its {expected:?} credential"
            );
        }
    }

    /// The credential carries a password, so the redacted round-trip is the one thing the
    /// compiler cannot check: without an arm in `merge_redacted_secrets` an edit would persist
    /// the literal "********" and destroy the stored credential.
    #[test]
    fn merge_redacted_secrets_preserves_the_instant_on_password() {
        let mut updated = CredentialType::InstantOnAccount {
            username: "scanopy@example.com".to_string(),
            password: inline(REDACTED_SECRET_SENTINEL),
            site: None,
        };
        updated.merge_redacted_secrets(&CredentialType::InstantOnAccount {
            username: "scanopy@example.com".to_string(),
            password: inline("real-portal-password"),
            site: None,
        });
        match &updated {
            CredentialType::InstantOnAccount {
                password: SecretValue::Inline { value },
                ..
            } => assert_eq!(value.expose_secret(), "real-portal-password"),
            _ => panic!("Expected InstantOnAccount with an inline password"),
        }
    }

    /// The password must be exposed on the wire to the daemon (which has to send it to HPE) and
    /// redacted everywhere else. A blank site is normalised to `None` rather than travelling as
    /// an empty string the client would have to treat as a wildcard.
    #[test]
    fn instant_on_query_payload_exposes_the_password_and_normalises_a_blank_site() {
        let cred = CredentialType::InstantOnAccount {
            username: "scanopy@example.com".to_string(),
            password: inline("portal-pw"),
            site: Some("   ".to_string()),
        };
        match cred.to_query_payload(None).unwrap() {
            CredentialQueryPayload::InstantOn(i) => {
                assert_eq!(i.username, "scanopy@example.com");
                assert_eq!(
                    i.password,
                    ResolvableSecret::Value {
                        value: "portal-pw".to_string()
                    }
                );
                assert_eq!(
                    i.site, None,
                    "a blank site means every site, not a site named ''"
                );
            }
            other => panic!("expected an InstantOn payload, got {other:?}"),
        }

        // Default serialization (API responses) must never leak the password, and the debug
        // rendering of the wire payload must not either.
        let json = serde_json::to_string(&cred).expect("serialize");
        assert!(!json.contains("portal-pw"));
        assert!(json.contains(REDACTED_SECRET_SENTINEL));
        assert!(!format!("{:?}", cred.to_query_payload(None).unwrap()).contains("portal-pw"));
    }

    /// The token secret carries the same redacted round-trip risk as every other secret.
    #[test]
    fn merge_redacted_secrets_preserves_the_proxmox_token_secret() {
        let token = |secret: &str| CredentialType::ProxmoxApiToken {
            port: 8006,
            token_id: "scanopy@pve!discovery".to_string(),
            token_secret: inline(secret),
        };
        let mut updated = token(REDACTED_SECRET_SENTINEL);
        updated.merge_redacted_secrets(&token("real-token-secret"));
        assert_eq!(updated, token("real-token-secret"));
    }

    /// The token ID must be the full `user@realm!tokenname`: the bare user or the bare token name
    /// is the usual paste mistake, and Proxmox answers either with a 401 that reads like a wrong
    /// secret.
    #[test]
    fn proxmox_token_id_must_name_user_realm_and_token() {
        let with_id = |token_id: &str| CredentialType::ProxmoxApiToken {
            port: 8006,
            token_id: token_id.to_string(),
            token_secret: inline("secret"),
        };
        for valid in [
            "scanopy@pve!discovery",
            "root@pam!scan_01",
            " ops@ldap!a.b-c ",
        ] {
            assert!(
                with_id(valid).validate().is_ok(),
                "{valid} should be accepted"
            );
        }
        for invalid in [
            "scanopy@pve",
            "discovery",
            "scanopy!discovery",
            "scanopy@pve!",
            "scanopy@pve!1token",
            "scan opy@pve!discovery",
        ] {
            assert!(
                with_id(invalid).validate().is_err(),
                "{invalid} should be rejected"
            );
        }
    }

    /// Binding is what says *which host a credential produces data about*. Instant On describes
    /// the switch it reports on — never the daemon's own machine, which runs nothing Instant On,
    /// and never a whole site, which would spray portal credentials at unrelated hosts.
    #[test]
    fn instant_on_targets_hosts_only() {
        let cred = CredentialTypeDiscriminants::InstantOnAccount.to_credential_type();
        assert_eq!(cred.targets(), vec![Target::Hosts]);
    }

    /// Stability and upstream support are independent axes. UniFi is the case that proves it:
    /// validated enough to be Stable, but still reading Ubiquiti's legacy undocumented API.
    #[test]
    fn upstream_support_is_independent_of_stability() {
        use crate::server::credentials::r#impl::types::UpstreamSupport;

        assert_eq!(
            CredentialTypeDiscriminants::UnifiApiKey.stability(),
            Stability::Stable
        );
        assert_eq!(
            CredentialTypeDiscriminants::UnifiApiKey.upstream_support(),
            UpstreamSupport::Undocumented
        );
        assert_eq!(
            CredentialTypeDiscriminants::InstantOnAccount.stability(),
            Stability::Beta
        );
        assert_eq!(
            CredentialTypeDiscriminants::InstantOnAccount.upstream_support(),
            UpstreamSupport::Undocumented
        );
        assert_eq!(
            CredentialTypeDiscriminants::SnmpCommunity.upstream_support(),
            UpstreamSupport::Vendor
        );
    }

    /// A port field must declare `FieldType::Port`, which is what gives it the 1-65535 range on
    /// the frontend. Typing one as `String` loses that validation silently, and the form used to
    /// recover the type by looking for "port" in the field's *label* — which misfired on Instant
    /// On's "Portal Account" and made a valid email unsaveable. The type is declared now, so this
    /// asserts the declaration holds for every credential type rather than trusting authors.
    #[test]
    fn port_fields_declare_the_port_type() {
        for disc in CredentialTypeDiscriminants::iter() {
            for field in disc.to_credential_type().field_definitions() {
                assert_eq!(
                    field.id == "port",
                    matches!(field.field_type, FieldType::Port),
                    "{disc:?} field '{}' ({:?}) must be FieldType::Port if and only if its id is \
                     \"port\"",
                    field.id,
                    field.field_type,
                );
            }
        }
    }

    /// A credential type's reach is declared once (`CredentialTypeDiscriminants::reach`). Its form
    /// fields and the payload it dispatches each state the same facts again, so they are checked
    /// against the declaration here: a port field the declaration names exists and is a port, a
    /// type that signs in through a login has no port of its own, and the payload's reach is the
    /// declared one carrying the credential's (or its login's) actual port.
    #[test]
    fn every_credential_type_dispatches_the_reach_it_declares() {
        use crate::server::credentials::r#impl::mapping::CredentialReach;
        use crate::server::ports::r#impl::base::PortType;

        // A port field's value, read off the stored credential's own serialisation.
        let port_value = |credential: &CredentialType, field: &str| -> u16 {
            let json = serde_json::to_value(credential).unwrap();
            u16::try_from(
                json[field]
                    .as_u64()
                    .unwrap_or_else(|| panic!("{credential:?} has no numeric '{field}'")),
            )
            .unwrap()
        };
        let has_port_field = |disc: CredentialTypeDiscriminants, field: &str| {
            disc.to_credential_type()
                .field_definitions()
                .iter()
                .any(|f| f.id == field && matches!(f.field_type, FieldType::Port))
        };
        let login = CredentialTypeDiscriminants::SshKey;
        let ReachDeclaration::LoginTransport { field: login_field } = login.reach() else {
            panic!("an SSH login is a login transport");
        };

        for disc in CredentialTypeDiscriminants::iter() {
            let declared = disc.reach();
            match declared {
                ReachDeclaration::OwnPortField { field }
                | ReachDeclaration::LoginTransport { field } => assert!(
                    has_port_field(disc, field),
                    "{disc:?} declares its port in '{field}', which is not a port field"
                ),
                ReachDeclaration::ThroughLogin => assert!(
                    !has_port_field(disc, "port"),
                    "{disc:?} signs in through a login, so its port is the login's, not a field of \
                     its own"
                ),
                ReachDeclaration::FixedUdpPorts(_) | ReachDeclaration::NoPort => {}
            }

            if disc.role() == CredentialRole::Login {
                continue;
            }
            let credential = disc.to_credential_type();
            let login_credential = login.to_credential_type();
            let payload = credential
                .to_query_payload(disc.requires_login().then_some(&login_credential))
                .unwrap_or_else(|| panic!("{disc:?} dispatches a payload"));
            match (declared, payload.reach()) {
                (ReachDeclaration::OwnPortField { field }, CredentialReach::OwnPorts(ports)) => {
                    assert_eq!(
                        ports,
                        vec![PortType::new_tcp(port_value(&credential, field))],
                        "{disc:?}"
                    )
                }
                (ReachDeclaration::FixedUdpPorts(numbers), CredentialReach::OwnPorts(ports)) => {
                    assert_eq!(
                        ports,
                        numbers
                            .iter()
                            .map(|n| PortType::new_udp(*n))
                            .collect::<Vec<_>>(),
                        "{disc:?}"
                    )
                }
                (ReachDeclaration::ThroughLogin, CredentialReach::ThroughLogin { port, .. }) => {
                    assert_eq!(
                        port,
                        PortType::new_tcp(port_value(&login_credential, login_field)),
                        "{disc:?}"
                    )
                }
                (ReachDeclaration::NoPort, CredentialReach::NoPort) => {}
                (declared, dispatched) => panic!(
                    "{disc:?} declares {declared:?} but dispatches a payload reaching {dispatched:?}"
                ),
            }
        }
    }
}

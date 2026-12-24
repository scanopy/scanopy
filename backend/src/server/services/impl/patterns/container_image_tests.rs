//! Definitions that identify a container by its image, beside the HTTP check that identifies the
//! same product outside a container. Bodies are trimmed from the products' own responses.

use std::collections::HashMap;
use std::net::IpAddr;

use uuid::Uuid;

use crate::daemon::discovery::service::base::DaemonDiscoveryService;
use crate::daemon::discovery::service::ops::DiscoveryOps;
use crate::server::credentials::r#impl::mapping::SnmpCredentialMapping;
use crate::server::discovery::r#impl::types::{DiscoveryType, HostNamingFallback};
use crate::server::ports::r#impl::base::PortType;
use crate::server::services::definitions::ServiceDefinitionRegistry;
use crate::server::services::r#impl::base::{
    DiscoverySessionServiceMatchParams, ServiceMatchBaselineParams, ServiceMatchServiceParams,
};
use crate::server::services::r#impl::container_image::is_bare_repository;
use crate::server::services::r#impl::endpoints::{Endpoint, EndpointResponse};
use crate::server::services::r#impl::patterns::{ClientProbe, Pattern};
use crate::server::services::r#impl::virtualization::{
    DockerVirtualization, ServiceVirtualization,
};
use crate::server::shared::attribution::AttributeSource;
use crate::server::shared::types::guest_state::GuestState;
use crate::tests::{host, ip_address, organization, site, subnet};

/// One response the daemon captured: port, path, status and body.
type Response<'a> = (PortType, &'a str, u16, &'a str);

/// `responses` as the daemon captured them from `ip`.
fn captured_from(ip: IpAddr, responses: &[Response]) -> Vec<EndpointResponse> {
    responses
        .iter()
        .map(|(port, path, status, body)| EndpointResponse {
            endpoint: Endpoint::for_pattern(*port, path).use_ip(ip),
            body: body.to_string(),
            headers: HashMap::new(),
            status: *status,
            over_tls: false,
            set_cookies: Vec::new(),
        })
        .collect()
}

/// Whether the registered definition `id` matches a container reported with `image` (or a host
/// with no container image, as an older daemon or a non-Docker install reports it) that answered
/// `responses`.
fn definition_matches(id: &str, image: Option<&str>, responses: &[Response]) -> bool {
    let organization = organization();
    let site = site(&organization.id);
    let subnet = subnet(&site.id);
    let ip_address = ip_address(&site.id, &subnet.id);
    let service =
        ServiceDefinitionRegistry::find_by_id(id).unwrap_or_else(|| panic!("{id} is registered"));

    let ports: Vec<PortType> = responses.iter().map(|(port, ..)| *port).collect();
    let endpoint_responses = captured_from(ip_address.base.ip_address, responses);
    let client_responses = HashMap::new();
    let baseline = ServiceMatchBaselineParams {
        subnet: &subnet,
        ip_address: &ip_address,
        all_ports: &ports,
        endpoint_responses: &endpoint_responses,
        virtualization_metadata: &None,
        virtualization_service_id: None,
        client_responses: &client_responses,
        managed_device: &None,
        dns_sd: &None,
        certificates: &[],
        fingerprints: &[],
        container_image: image,
    };
    let discovery_type = DiscoveryType::Network {
        subnet_ids: None,
        host_naming_fallback: HostNamingFallback::BestService,
        snmp_credentials: SnmpCredentialMapping::default(),
    };
    let params = DiscoverySessionServiceMatchParams {
        host_id: &Uuid::new_v4(),
        gateway_ips: &[],
        daemon_id: &Uuid::new_v4(),
        site_id: &Uuid::new_v4(),
        discovery_type: &discovery_type,
        baseline_params: &baseline,
        service_params: ServiceMatchServiceParams {
            service_definition: service.clone(),
            matched_services: &vec![],
            claimed_ports: &vec![],
            unbound_ports: &ports,
        },
    };
    service.discovery_pattern().matches(&params).is_ok()
}

const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// GH #877: `branding.app-name` renames the manifest, so a renamed Glance is found by its image,
/// at any tag or digest, and only by its image.
#[test]
fn a_renamed_glance_is_identified_by_its_image() {
    let renamed = [(
        PortType::Http8080,
        "/manifest.json",
        200,
        r#"{"name": "Homelab"}"#,
    )];
    for image in [
        "glanceapp/glance".to_string(),
        "glanceapp/glance:v0.8.4".to_string(),
        format!("docker.io/glanceapp/glance@{DIGEST}"),
    ] {
        assert!(
            definition_matches("Glance", Some(&image), &renamed),
            "{image}"
        );
    }
    assert!(!definition_matches("Glance", None, &renamed));
    assert!(!definition_matches(
        "Glance",
        Some("ghcr.io/glanceapp/glance"),
        &renamed
    ));

    // A default-branded install outside Docker still names itself.
    let default = [(
        PortType::Http8080,
        "/manifest.json",
        200,
        r#"{"name": "Glance"}"#,
    )];
    assert!(definition_matches("Glance", None, &default));
}

/// GH #880: the parser's `/health` names nothing, so the image is all there is, and Profilarr's
/// own repository is not the parser's.
#[test]
fn profilarr_and_its_parser_are_told_apart_by_image() {
    let health = [(
        PortType::Http5000,
        "/health",
        200,
        r#"{"status":"healthy","version":"2.0.0"}"#,
    )];
    let parser = "ghcr.io/dictionarry-hub/profilarr-parser:develop";
    let profilarr = "ghcr.io/dictionarry-hub/profilarr:develop";

    assert!(definition_matches("Profilarr Parser", Some(parser), &[]));
    assert!(!definition_matches("Profilarr Parser", None, &health));
    assert!(!definition_matches(
        "Profilarr Parser",
        Some(profilarr),
        &[]
    ));
    assert!(definition_matches("Profilarr", Some(profilarr), &[]));
    assert!(!definition_matches("Profilarr", Some(parser), &health));
}

/// GH #871: Stirling PDF is a Spring Boot app and answers the actuator, so Spring Boot stands
/// down for it, by image and by its manifest.
#[test]
fn stirling_pdf_is_not_identified_as_spring_boot() {
    let actuator = (
        PortType::Http8080,
        "/actuator/health",
        200,
        r#"{"status":"UP"}"#,
    );
    let manifest = (
        PortType::Http8080,
        "/manifest.json",
        200,
        r#"{"name": "Stirling PDF", "short_name": "Stirling PDF"}"#,
    );
    let image = "stirlingtools/stirling-pdf:latest";

    assert!(definition_matches("Stirling PDF", Some(image), &[actuator]));
    assert!(!definition_matches("Spring Boot", Some(image), &[actuator]));
    assert!(definition_matches(
        "Stirling PDF",
        None,
        &[actuator, manifest]
    ));
    assert!(!definition_matches(
        "Spring Boot",
        None,
        &[actuator, manifest]
    ));

    // Any other Spring Boot app is still Spring Boot.
    assert!(definition_matches(
        "Spring Boot",
        Some("eclipse-temurin:21"),
        &[actuator]
    ));
    assert!(!definition_matches(
        "Stirling PDF",
        Some("eclipse-temurin:21"),
        &[actuator]
    ));
}

/// GH #874: NPMplus and Nginx Proxy Manager each answer as themselves and never as the other.
#[test]
fn npmplus_and_nginx_proxy_manager_do_not_cross_match() {
    let npmplus_manifest = (
        PortType::new_tcp(81),
        "/manifest.webmanifest",
        200,
        r#"{"name": "NPMplus", "short_name": "NPMplus"}"#,
    );
    let npm_admin = (
        PortType::new_tcp(81),
        "",
        200,
        "<!doctype html><html><head><title>Nginx Proxy Manager</title></head></html>",
    );
    let npmplus = "docker.io/zoeyvid/npmplus:latest";
    let npm = "jc21/nginx-proxy-manager:latest";

    // The released admin UI on 81, as served over HTTPS.
    let npmplus_index = (
        PortType::new_tcp(81),
        "/",
        200,
        "<!DOCTYPE html>\n<html lang=\"en\">\n\t<head>\n\t\t<title>NPMplus</title>\n\t\t<link rel=\"manifest\" href=\"/images/favicon/site.webmanifest\" />",
    );

    assert!(definition_matches("NPMplus", Some(npmplus), &[]));
    assert!(definition_matches("NPMplus", None, &[npmplus_manifest]));
    assert!(definition_matches("NPMplus", None, &[npmplus_index]));
    assert!(!definition_matches(
        "Nginx Proxy Manager",
        None,
        &[npmplus_index]
    ));
    assert!(!definition_matches(
        "Nginx Proxy Manager",
        Some(npmplus),
        &[npmplus_manifest, npm_admin]
    ));
    assert!(!definition_matches(
        "Nginx Proxy Manager",
        None,
        &[npmplus_manifest]
    ));

    assert!(definition_matches(
        "Nginx Proxy Manager",
        Some(npm),
        &[npm_admin]
    ));
    assert!(!definition_matches("NPMplus", Some(npm), &[npm_admin]));
}

/// GH #870: the GUI on 8384 identifies Syncthing with or without the sync port published.
#[test]
fn syncthing_is_identified_by_its_gui_on_8384() {
    let gui = (
        PortType::new_tcp(8384),
        "/",
        200,
        r#"<html lang="en" ng-app="syncthing" ng-controller="SyncthingController">"#,
    );
    assert!(definition_matches("Syncthing", None, &[gui]));
    assert!(definition_matches(
        "Syncthing",
        None,
        &[gui, (PortType::new_tcp(22000), "/", 0, "")]
    ));
    assert!(definition_matches(
        "Syncthing",
        Some("lscr.io/linuxserver/syncthing:1.29.5"),
        &[]
    ));
    // A page that only mentions Syncthing, a dashboard's link to it, is not Syncthing.
    assert!(!definition_matches(
        "Syncthing",
        None,
        &[(
            PortType::new_tcp(8384),
            "/",
            200,
            "<a href=\"/sync\">Syncthing</a>"
        )]
    ));
}

/// GH #879: Prowlarr's manifest on its default port.
#[test]
fn prowlarr_is_identified_on_9696() {
    let manifest = (
        PortType::new_tcp(9696),
        "/Content/manifest.json",
        200,
        r#"{"name": "Prowlarr", "short_name": "Prowlarr"}"#,
    );
    assert!(definition_matches("Prowlarr", None, &[manifest]));
}

/// Every image a definition names is a bare repository: a tag or digest there would be ignored by
/// the comparison and read as though it narrowed the match.
#[test]
fn every_container_image_pattern_names_a_bare_repository() {
    fn images<'a>(pattern: &Pattern<'a>, out: &mut Vec<&'a str>) {
        match pattern {
            Pattern::ContainerImage(repositories) => out.extend(repositories.iter().copied()),
            Pattern::AnyOf(patterns) | Pattern::AllOf(patterns) => {
                patterns.iter().for_each(|p| images(p, out))
            }
            Pattern::Not(pattern) | Pattern::Optional(pattern) => images(pattern, out),
            _ => {}
        }
    }

    let mut found = 0;
    for definition in ServiceDefinitionRegistry::all_service_definitions() {
        let pattern = definition.discovery_pattern();
        let mut repositories = Vec::new();
        images(&pattern, &mut repositories);
        for repository in repositories {
            found += 1;
            assert!(
                is_bare_repository(repository),
                "{}: {repository} is not a bare repository",
                definition.name()
            );
        }
    }
    assert!(found > 0, "no definition names a container image");
}

/// What a scan makes of a container created from `image` that answers `responses`, by service
/// name. `runtime` is whether it reached the scan as a container of the host, or as a host of its
/// own on the LAN. `probes` are the client probes that got an answer, and the port of each.
async fn services_found(
    image: &str,
    runtime: bool,
    responses: &[Response<'_>],
    probes: &[(ClientProbe, PortType)],
) -> Vec<String> {
    let service = DaemonDiscoveryService::running_for_test(Uuid::new_v4()).await;
    let ops = DiscoveryOps::new(&service, DiscoveryType::default());
    let site_id = Uuid::new_v4();
    let subnet = subnet(&site_id);
    let ip_address = ip_address(&site_id, &subnet.id);
    let ports: Vec<PortType> = responses
        .iter()
        .map(|(port, ..)| *port)
        .chain(probes.iter().map(|(_, port)| *port))
        .collect();
    let client_responses: HashMap<ClientProbe, Vec<PortType>> = probes
        .iter()
        .map(|(probe, port)| (*probe, vec![*port]))
        .collect();
    let endpoint_responses = captured_from(ip_address.base.ip_address, responses);
    let container = runtime.then(|| {
        ServiceVirtualization::Docker(DockerVirtualization {
            container_name: Some("app".to_string()),
            container_id: Some("4f1c2a".to_string()),
            orchestration: None,
            image: Some(image.to_string()),
            state: GuestState::Running,
        })
    });
    let (services, _) = ops
        .match_services(
            &host(&site_id),
            &ServiceMatchBaselineParams {
                subnet: &subnet,
                ip_address: &ip_address,
                all_ports: &ports,
                endpoint_responses: &endpoint_responses,
                virtualization_metadata: &container,
                virtualization_service_id: None,
                client_responses: &client_responses,
                managed_device: &None,
                dns_sd: &None,
                certificates: &[],
                fingerprints: &[],
                container_image: Some(image),
            },
            &[],
            &Uuid::new_v4(),
            &site_id,
            AttributeSource::DaemonSelfReport,
        )
        .expect("matching runs");
    services
        .iter()
        .map(|s| s.base.service_definition.name().to_string())
        .collect()
}

/// GH #933: a container is what its image says, whatever its pages say. Every image a definition
/// names is put to pages that identify other products, in both ways a container is scanned.
#[tokio::test]
async fn a_known_image_wins_over_a_page_naming_another_product() {
    let zabbix = "<!DOCTYPE html><html><head><meta name=\"Author\" content=\"Zabbix SIA\" /><title>Zabbix</title></head></html>";
    let grafana = "<!DOCTYPE html><html lang=\"en\"><head><title>Grafana</title></head><body class=\"theme-dark app-grafana\"><div id=\"reactRoot\"></div></body></html>";
    let pages = [
        (PortType::Http, "/zabbix", 200, zabbix),
        (PortType::Http3000, "/login", 200, grafana),
    ];
    let mut wrong = Vec::new();
    for definition in ServiceDefinitionRegistry::all_service_definitions() {
        for image in definition.discovery_pattern().container_images() {
            for runtime in [true, false] {
                let found = services_found(image, runtime, &pages, &[]).await;
                if !found.iter().any(|name| name == definition.name())
                    || found
                        .iter()
                        .any(|name| name == "Zabbix" || name == "Grafana")
                {
                    wrong.push(format!("{image} (runtime: {runtime}) is {found:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // An image no definition names is still identified by its page.
    let found = services_found("example/unknown", true, &pages[..1], &[]).await;
    assert_eq!(found, ["Zabbix"]);
}

/// A container on the LAN can run an agent beside its product. The agent answered in its own
/// protocol, so the image does not rule it out the way it rules out a page.
#[tokio::test]
async fn an_agent_that_answered_its_probe_is_found_beside_a_known_image() {
    let agent = (ClientProbe::ZabbixAgent, PortType::new_tcp(10050));
    let found = services_found("glanceapp/glance", false, &[], &[agent]).await;
    assert!(found.iter().any(|name| name == "Glance"), "{found:?}");
    assert!(found.iter().any(|name| name == "Zabbix Agent"), "{found:?}");
}

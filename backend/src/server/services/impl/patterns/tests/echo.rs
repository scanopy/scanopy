//! No service is identified by the words of the request the daemon sent. Pages are captured from
//! the products and cut to the markup around what identifies them.

use super::*;

/// Audiobookshelf 3.0.1 sends every unknown address to its login page and keeps the address in
/// the page, URL-encoded. GH #933: that identified it as Zabbix, Sidekiq and Nagios.
const AUDIOBOOKSHELF_LOGIN: &str = r#"<script>self.__next_f.push([1,"0:{\"P\":null,\"c\":[\"\",\"login?redirect={url_path}\"],\"q\":\"?redirect={url_path}\",\"i\":false}"])</script>"#;

/// Each product's own page, next to pages that only hold the address they were asked for: an echo
/// server (`traefik/whoami`), Audiobookshelf, and a page linking to a dashboard elsewhere.
#[test]
fn a_page_identifies_its_product_and_not_the_path_it_was_asked_for() {
    let zabbix = r#"<!DOCTYPE html><html lang="en"><head><title>Zabbix docker: Zabbix</title><meta name="Author" content="Zabbix SIA" /></head></html>"#;
    let sidekiq = r#"<!doctype html><html dir="ltr" lang="en"><head><title>[DEVELOPMENT] Sidekiq</title><link href="/sidekiq/stylesheets/style.css" media="screen" rel="stylesheet" type="text/css"></head><body class="admin" data-locale="en"><footer><div class="container"><ul class="nav"><li><p><b>Sidekiq v8.1.8</b></p></li></ul></div></footer></body></html>"#;
    let nagios = r#"<html class="dark"><head><title>Nagios: 127.0.0.1</title></head><body id="root"><iframe src="side.php" name="side"></iframe><iframe src="main.php" name="main"></iframe></body></html>"#;
    let emby = r#"{"LocalAddresses":[],"RemoteAddresses":[],"ServerName":"153749ff1a02","Version":"4.10.3.0","Id":"c9e058150e364973bfe938d6de7bdfd2"}"#;
    let emby_4_3 = r#"<html><head><meta name="application-name" content="Emby"></head></html>"#;
    let whoami = "Hostname: 4f1c2a\nIP: 192.168.7.230\nGET {path} HTTP/1.1\nHost: 192.168.7.230\nUser-Agent: scanopy\n";
    let link = r#"<html><head><title>Admin</title></head><body><a href="{path}">Dashboard</a></body></html>"#;

    for (id, port, path, page) in [
        ("Zabbix", PortType::Http, "/zabbix", zabbix),
        ("Sidekiq", PortType::Http3000, "/sidekiq", sidekiq),
        ("Sidekiq", PortType::Http, "/sidekiq", sidekiq),
        ("Nagios", PortType::Http, "/nagios", nagios),
        (
            "Emby",
            PortType::new_tcp(8096),
            "/emby/System/Info/Public",
            emby,
        ),
        ("Emby", PortType::new_tcp(8096), "/", emby_4_3),
    ] {
        assert!(
            definition_matches_response(id, port, path, &[], page),
            "{id} is not identified by its own page"
        );
        for other in [whoami, AUDIOBOOKSHELF_LOGIN, link, NGINX_WELCOME] {
            assert!(
                !definition_matches_response(id, port, path, &[], &echoing(other, path)),
                "{id} matched {other}"
            );
        }
    }
}

/// The package's script, as pfSense serves it without a login. Captured from the package source.
#[test]
fn pf_blocker_ng_is_identified_by_its_script() {
    let script = "/*\n * pfBlockerNG.js\n *\n * part of pfSense (https://www.pfsense.org)\n * Copyright (c) 2016-2026 Rubicon Communications, LLC (Netgate)\n * Copyright (c) 2015-2024 BBcan177@gmail.com\n * All rights reserved.\n";
    assert!(definition_matches_host(
        "pfBlockerNG",
        "28:6F:B9:00:00:01",
        &[PortType::DnsTcp, PortType::DnsUdp, PortType::Http],
        &[(
            PortType::Http,
            "/pfblockerng/pfBlockerNG.js",
            200,
            &[],
            script
        )]
    ));
}

/// Bodies a device sends for every path it is asked for, whatever the path. A Kasa plug answers
/// `/bigbluebutton/api` and `/ipa/ui` with its one page; an SPA serves its shell; some servers echo
/// the path they did not find, with a 200.
const CATCH_ALL_BODIES: &[(&str, &str)] = &[
    (
        "Kasa page",
        "<html><body><center>200 OK</center></body></html>",
    ),
    ("empty body", ""),
    (
        "SPA shell",
        "<!doctype html><html><head><title>App</title></head><body><div id=\"app\"></div></body></html>",
    ),
    ("path echo", "<html><body>No page at {path}</body></html>"),
    // A single-page app writes the URL into its page for the browser, as Next.js does.
    (
        "JSON-escaped echo",
        r#"<script>self.__next_f.push([1,"{json_path}"])</script><script>{"next":"{json_slash_path}"}</script>"#,
    ),
    // A login page keeps the address it sends the visitor back to.
    (
        "URL-encoded echo",
        r#"<html><body><a href="/login?redirect={url_path}">Sign in</a></body></html>"#,
    ),
    (
        "HTML-escaped echo",
        "<html><body>No page at {html_path} or {html_decimal_path}</body></html>",
    ),
    // A site that makes a page out of any address titles it with the last word.
    (
        "page named after the path",
        "<html><head><title>{word}</title></head><body><h1>{word}</h1></body></html>",
    ),
];

/// `body` with the path of the request written in as each placeholder says.
fn echoing(body: &str, path: &str) -> String {
    let word = path
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or_default();
    body.replace("{path}", path)
        .replace("{json_path}", &path.replace('/', "\\u002F"))
        .replace("{json_slash_path}", &path.replace('/', "\\/"))
        .replace("{url_path}", &urlencoding::encode(path))
        .replace("{html_path}", &path.replace('/', "&#x2F;"))
        .replace("{html_decimal_path}", &path.replace('/', "&#47;"))
        .replace("{word}", word)
}

/// No definition matches on what a catch-all web server says for every path. Each definition is
/// put to a host that has open exactly the ports its pattern names and answers each request with
/// one catch-all body at 200. A match there that the same host does not give with no responses at
/// all came from the endpoint text alone, which a catch-all server cannot be trusted to mean.
#[test]
fn no_definition_matches_a_catch_all_web_server() {
    // Nokia Shanghai Bell: a vendor no definition names.
    let unlisted_mac = "28:6F:B9:00:00:01";
    let mut false_positives = Vec::new();

    for definition in ServiceDefinitionRegistry::all_service_definitions() {
        let endpoints = definition.discovery_pattern().endpoints();
        if endpoints.is_empty() {
            continue;
        }
        let mut ports: Vec<PortType> = endpoints
            .iter()
            .map(|e| e.port_type)
            .chain(definition.discovery_pattern().ports())
            .collect();
        ports.sort_by_key(|p| (p.number(), p.protocol()));
        ports.dedup();

        let matches_with = |body: Option<&str>| {
            let mut ctx = TestContext::new();
            ctx.ip_address.base.mac_address = Some(MacEvidence::new(
                MacEvidenceValue(unlisted_mac.parse().expect("valid MAC")),
                AttributeSource::ArpReply,
            ));
            ctx.pi = definition.clone();
            if let Some(body) = body {
                ctx.endpoint_responses = endpoints
                    .iter()
                    .map(|endpoint| EndpointResponse {
                        endpoint: endpoint.use_ip(ctx.ip_address.base.ip_address),
                        body: echoing(body, &endpoint.path),
                        headers: HashMap::new(),
                        status: 200,
                        over_tls: false,
                        set_cookies: Vec::new(),
                    })
                    .collect();
            }
            let baseline = ctx.create_baseline_params(&ports);
            let params = ctx.create_params_with_ports(&baseline, &ports);
            ctx.pi.discovery_pattern().matches(&params).is_ok()
        };

        if matches_with(None) {
            continue;
        }
        for (shape, body) in CATCH_ALL_BODIES {
            if matches_with(Some(body)) {
                false_positives.push(format!("{} ({shape})", definition.name()));
            }
        }
    }

    assert!(
        false_positives.is_empty(),
        "definitions matching a catch-all web server: {false_positives:?}"
    );
}

/// What a scan stored before v0.20.8 for a page that only wrote the path back, at the top level
/// and nested the way a generic definition stores it, next to reasons that say more than the path.
#[test]
fn a_reason_rests_on_the_request_path_when_the_path_holds_its_text() {
    let reason = |text: &str| MatchReason::Reason(text.to_string());
    let zabbix = r#"Response for 172.18.0.2:80/zabbix contained "zabbix" in body"#;
    let sidekiq = r#"Response for 172.18.0.2:3000/sidekiq contained "sidekiq" in body and status code was 200 was in range 200..300"#;
    let emby = r#"Response for 10.0.0.5:8096/emby/System/Info/Public contained "Emby" in body"#;
    for stored in [zabbix, sidekiq, emby] {
        assert!(reason(stored).rests_on_request_path(), "{stored}");
    }
    let nagios = r#"Response for 10.0.0.5:80/nagios contained "nagios" in body"#;
    assert!(
        MatchReason::Container("Generic service".to_string(), vec![reason(nagios)])
            .rests_on_request_path()
    );

    for stored in [
        r#"Response for 172.18.0.2:80/zabbix contained "Zabbix SIA" in body"#,
        r#"Response for 10.0.0.5:8080/manifest.json contained "Glance" in body"#,
        "Port 80/tcp is open",
    ] {
        assert!(!reason(stored).rests_on_request_path(), "{stored}");
    }
    let minio = r#"Response for 10.0.0.5:9000/minio/health/live contained "" in body and status code was 200 was in range 200..300"#;
    assert!(
        !MatchReason::Container("All of".to_string(), vec![reason(minio)]).rests_on_request_path()
    );
}

/// The rule the catch-all test samples, read off every definition: a definition that also needs
/// evidence that host lacks, such as a MAC vendor, passes it whatever text it looks for.
#[test]
fn no_endpoint_path_contains_the_text_looked_for() {
    fn contained<'a>(pattern: &Pattern<'a>, out: &mut Vec<(&'a str, &'a str)>) {
        match pattern {
            Pattern::Endpoint(_, path, text, _) => {
                if !text.is_empty() && path.to_lowercase().contains(&text.to_lowercase()) {
                    out.push((path, text));
                }
            }
            Pattern::AnyOf(patterns) | Pattern::AllOf(patterns) => {
                patterns.iter().for_each(|p| contained(p, out))
            }
            Pattern::Not(pattern) | Pattern::Optional(pattern) => contained(pattern, out),
            _ => {}
        }
    }

    for definition in ServiceDefinitionRegistry::all_service_definitions() {
        let pattern = definition.discovery_pattern();
        let mut found = Vec::new();
        contained(&pattern, &mut found);
        assert!(found.is_empty(), "{}: {found:?}", definition.name());
    }
}

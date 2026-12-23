use uuid::Uuid;

use super::{
    Email, EmailCategory, InlineImage,
    components::{
        BannerCount, TagItem, render_card, render_count_banner, render_section, render_tag_bag,
    },
    compose::html_escape,
    links,
};
use crate::server::{
    digest::payload::{
        AffectedHostCard, DiscoveryDigestPayload, EntityFreshness, InterfaceSummary,
        IpAddressSummary, PortSummary, ServiceSummary, SubnetSummary, VlanSummary,
    },
    email::logos::LogoSize,
    shared::{
        concepts::Concept, entities::EntityDiscriminants, types::metadata::EntityMetadataProvider,
    },
};

/// Per-discovery-session digest: hosts added/changed/stale and VLANs, then the subnets scanned.
/// The run's warnings are Issues, which the Issue emails cover. Holds the computed payload plus the
/// installed app's `public_url`, used to build absolute deep-links into the UI.
pub struct DiscoveryDigest<'a> {
    pub payload: &'a DiscoveryDigestPayload,
    pub base_url: &'a str,
}

impl Email for DiscoveryDigest<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!("{}: {}", TITLE, self.payload.site_name)
    }

    fn preview(&self) -> String {
        let payload = self.payload;
        let counts: Vec<String> = [
            (payload.hosts_added.len(), "new host", "new hosts"),
            (payload.hosts_changed.len(), "changed host", "changed hosts"),
            (payload.hosts_stale.len(), "stale host", "stale hosts"),
            (payload.vlans_added.len(), "new VLAN", "new VLANs"),
            (payload.vlans_stale.len(), "stale VLAN", "stale VLANs"),
        ]
        .into_iter()
        .filter(|(count, _, _)| *count > 0)
        .map(|(count, one, many)| format!("{count} {}", if count == 1 { one } else { many }))
        .collect();
        match counts.split_last() {
            None => format!("No changes on {}", payload.site_name),
            Some((last, [])) => format!("{last} on {}", payload.site_name),
            Some((last, rest)) => {
                format!("{} and {last} on {}", rest.join(", "), payload.site_name)
            }
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::DiscoveryDigest
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        "discovery_digest"
    }

    fn body_html(&self) -> String {
        let payload = self.payload;
        let started = payload
            .started_at
            .format("%b %-d, %Y %H:%M UTC")
            .to_string();
        let finished = payload
            .finished_at
            .format("%b %-d, %Y %H:%M UTC")
            .to_string();
        let base = self.base_url.trim_end_matches('/');
        // Carries `{base_url}` / `{utm}`, which `render_html` expands. The
        // entity links below are built per id, so they resolve `base` here.
        let settings_url = links::SETTINGS_EMAIL;

        let run = RunLinks {
            base,
            discovery_id: payload.discovery_id,
            email: self,
        };

        // What changed on the network, with what the scan covered as one line under the header.
        let scope_line = render_scope_line(payload, &started, &finished);
        let summary_section = render_summary_banner(payload);
        let legend_section = if payload.has_changes() {
            render_legend(payload.stale_after_hours)
        } else {
            String::new()
        };
        let subnets_section = render_subnets_section(&payload.subnets_scanned, base, self);
        let [
            hosts_added_section,
            hosts_stale_section,
            hosts_changed_section,
        ] = self.host_sections().map(|(heading, cards, children)| {
            render_host_cards_section(heading, cards, children, base, self)
        });
        let vlans_added_section = render_vlan_list_section("VLANs detected", &payload.vlans_added);
        let vlans_stale_section = render_vlan_list_section("Stale VLANs", &payload.vlans_stale);
        let open_scan_link = run.href().map_or_else(String::new, |href| {
            format!(
                r#"<p style="margin: 24px 0 0 0; font-size: 14px;"><a href="{href}" style="color: #2563eb;">Open this scan in Scanopy</a></p>"#,
                href = html_escape(&href),
            )
        });

        BODY.replace("{site_name}", &html_escape(&payload.site_name))
            .replace("{scope_line}", &scope_line)
            .replace("{settings_url}", settings_url)
            .replace("{summary_section}", &summary_section)
            .replace("{legend_section}", &legend_section)
            .replace("{hosts_added_section}", &hosts_added_section)
            .replace("{hosts_stale_section}", &hosts_stale_section)
            .replace("{hosts_changed_section}", &hosts_changed_section)
            .replace("{vlans_added_section}", &vlans_added_section)
            .replace("{vlans_stale_section}", &vlans_stale_section)
            .replace("{subnets_section}", &subnets_section)
            .replace("{open_scan_link}", &open_scan_link)
    }

    /// The logo of each service the host cards show, once each.
    fn body_inline_images(&self) -> Vec<InlineImage> {
        let logos: Vec<InlineImage> = self
            .host_sections()
            .into_iter()
            .flat_map(|(_, cards, children)| cards.iter().map(move |c| children.apply(c)))
            .flat_map(|card| card.services)
            .filter_map(|s| s.logo)
            .filter_map(|logo| InlineImage::logo(logo, LogoSize::Tag))
            .collect();
        InlineImage::distinct(&logos)
    }
}

impl DiscoveryDigest<'_> {
    /// The host card sections, in the order the body draws them: heading, cards, and which of
    /// each host's children its card shows.
    fn host_sections(&self) -> [(&'static str, &[AffectedHostCard], CardChildren); 3] {
        [
            (
                "New hosts discovered",
                &self.payload.hosts_added,
                CardChildren::All,
            ),
            ("Stale hosts", &self.payload.hosts_stale, CardChildren::All),
            (
                "Hosts with changes",
                &self.payload.hosts_changed,
                CardChildren::ChangedOnly,
            ),
        ]
    }
}

/// The link into the run's historical discovery view: the `discovery-history-detail` modal on the
/// history page. `None` for a digest queued before the run's id was carried.
struct RunLinks<'a> {
    base: &'a str,
    discovery_id: Option<Uuid>,
    email: &'a dyn Email,
}

impl RunLinks<'_> {
    fn href(&self) -> Option<String> {
        let id = self.discovery_id?;
        // UTM goes in the query, before the fragment that selects the history page.
        let url = self.email.with_utm(&format!(
            "{}/?modal=discovery-history-detail&id={id}",
            self.base
        ));
        Some(format!("{url}#discovery-history"))
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// "Scan ran {start} → {end} across 4 subnets."
fn render_scope_line(payload: &DiscoveryDigestPayload, started: &str, finished: &str) -> String {
    let mut line = format!("Scan ran {started} → {finished}");
    let subnets = payload.subnets_scanned.len() as u32;
    if subnets > 0 {
        line.push_str(&format!(" across {}", plural(subnets, "subnet", "subnets")));
    }
    line.push('.');
    format!(
        r#"<p style="margin: 0 0 20px 0; font-size: 14px; line-height: 20px; color: #6b7280;">{line}</p>"#
    )
}

const TITLE: &str = "Discovery scan summary";

const BODY: &str = r#"                    <!-- Main Content -->
                    <tr>
                        <td style="padding: 0 40px 20px 40px;">
                            <h1 style="margin: 0 0 20px 0; font-size: 24px; font-weight: 600; color: #1a1a1a; text-align: center;">Discovery scan summary</h1>
                            <p style="margin: 0 0 8px 0; font-size: 16px; line-height: 24px; color: #4a4a4a;">Site: <strong>{site_name}</strong></p>
                            {scope_line}
                            {summary_section}
                            {legend_section}
                            {hosts_added_section}
                            {hosts_stale_section}
                            {hosts_changed_section}
                            {vlans_added_section}
                            {vlans_stale_section}
                            {subnets_section}
                            {open_scan_link}
                        </td>
                    </tr>

                    <!-- Settings Link -->
                    <tr>
                        <td style="padding: 0 40px 30px 40px; border-top: 1px solid #e5e7eb;">
                            <p style="margin: 20px 0 0 0; font-size: 13px; line-height: 18px; color: #9ca3af;">You're receiving this because you have access to {site_name} on Scanopy. <a href="{settings_url}" style="color: #2563eb;">Manage email preferences</a>.</p>
                        </td>
                    </tr>
"#;

const MAX_HOST_CARDS_INLINE: usize = 5;

/// Field row inside a host card: bold label + inline tag bag below it.
/// Hidden entirely when the tag bag is empty.
fn render_tag_row(label: &str, tags: &[TagItem]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    format!(
        r#"<div style="margin: 0 0 10px 0; font-size: 13px;"><div style="font-weight: 600; color: #4b5563; margin: 0 0 4px 0;">{label}</div><div>{tags}</div></div>"#,
        label = html_escape(label),
        tags = render_tag_bag(tags),
    )
}

/// Glyph legend explaining the per-tag status encoding. No colour — colour
/// stays bound to the entity type. Placed at the top of the body just
/// below the summary banner.
///
/// The staleness window is per-site, so the legend states this site's
/// effective value rather than a fixed rule. Wording matches the app's badge
/// ("Stale") so the same entity reads the same way in both places.
fn render_legend(stale_after_hours: i64) -> String {
    let window = humanize_hours(stale_after_hours);
    format!(
        r#"<div style="margin: 0 0 16px 0; padding: 10px 14px; background-color: #f9fafb; border-radius: 6px; font-size: 12px; color: #4b5563; line-height: 1.5;"><div style="margin: 0 0 6px 0;"><span style="margin-right: 14px;">(<strong>+</strong> new)</span><span style="margin-right: 14px;">(current)</span><span>(<strong>◷</strong> <em>stale</em>)</span></div><div style="font-size: 12px; color: #6b7280;"><strong>◷</strong> means discovery hasn't observed this entity for {window}, this site's staleness window. It doesn't mean the entity was removed — it may simply be powered off or out of reach. Entities this scan didn't cover aren't listed at all.</div></div>"#,
    )
}

/// "672" → "28 days". Whole days when it divides evenly, hours otherwise.
fn humanize_hours(hours: i64) -> String {
    let plural = |n: i64, unit: &str| {
        if n == 1 {
            format!("1 {unit}")
        } else {
            format!("{n} {unit}s")
        }
    };
    if hours >= 24 && hours % 24 == 0 {
        plural(hours / 24, "day")
    } else {
        plural(hours, "hour")
    }
}

fn render_subnets_section(subnets: &[SubnetSummary], base: &str, email: &dyn Email) -> String {
    if subnets.is_empty() {
        return String::new();
    }
    let color = EntityDiscriminants::Subnet.color();
    let tags: Vec<TagItem> = subnets
        .iter()
        .map(|s| TagItem {
            label: s.label.clone(),
            color,
            status: Default::default(),
            href: Some(email.with_utm(&format!("{base}/?modal=subnet-editor&id={}", s.id))),
            logo: None,
        })
        .collect();
    let header = format!("Subnets scanned ({})", subnets.len());
    render_section(&header, &render_tag_bag(&tags))
}

fn render_vlan_list_section(heading: &str, vlans: &[VlanSummary]) -> String {
    if vlans.is_empty() {
        return String::new();
    }
    let color = EntityDiscriminants::Vlan.color();
    let tags: Vec<TagItem> = vlans
        .iter()
        .map(|v| {
            let label = if v.name.is_empty() {
                format!("VLAN {}", v.vlan_number)
            } else {
                format!("VLAN {} — {}", v.vlan_number, v.name)
            };
            TagItem {
                label,
                color,
                status: Default::default(),
                href: None, // VLANs aren't deep-linkable in the UI
                logo: None,
            }
        })
        .collect();
    let header = format!("{} ({})", heading, vlans.len());
    render_section(&header, &render_tag_bag(&tags))
}

/// Counts of what changed, above the sections that list it. Only the counts that are not zero;
/// no banner at all when nothing changed. Subnets scanned is scope, and sits in the scope line.
fn render_summary_banner(payload: &DiscoveryDigestPayload) -> String {
    let count = |count: usize, label| BannerCount {
        count,
        label,
        color: None,
    };
    render_count_banner(&[
        count(payload.hosts_added.len(), "new hosts"),
        count(payload.hosts_stale.len(), "stale hosts"),
        count(payload.hosts_changed.len(), "changed hosts"),
        count(payload.vlans_added.len(), "VLANs detected"),
        count(payload.vlans_stale.len(), "stale VLANs"),
    ])
}

/// Which of a host's children its card shows.
#[derive(Clone, Copy)]
enum CardChildren {
    /// Its whole footprint. A new host's children are all new; a stale host's last-known
    /// children are what went quiet with it.
    All,
    /// Only those that changed this scan. A changed host is listed for those, and the host link
    /// opens the rest.
    ChangedOnly,
}

impl CardChildren {
    fn apply(self, card: &AffectedHostCard) -> AffectedHostCard {
        match self {
            Self::All => card.clone(),
            Self::ChangedOnly => AffectedHostCard {
                host: card.host.clone(),
                status: card.status,
                services: card
                    .services
                    .iter()
                    .filter(|s| s.is_fresh)
                    .cloned()
                    .collect(),
                ip_addresses: card
                    .ip_addresses
                    .iter()
                    .filter(|i| i.is_fresh)
                    .cloned()
                    .collect(),
                interfaces: card
                    .interfaces
                    .iter()
                    .filter(|i| i.is_fresh)
                    .cloned()
                    .collect(),
                ports: card.ports.iter().filter(|p| p.is_fresh).cloned().collect(),
            },
        }
    }
}

/// Render one section of host cards. Sections with more than 5 cards put
/// the overflow inside `<details>` so recipients can opt-in to the full
/// list. Summary reads "Show {N} more hosts".
fn render_host_cards_section(
    heading: &str,
    cards: &[AffectedHostCard],
    children: CardChildren,
    base: &str,
    email: &dyn Email,
) -> String {
    if cards.is_empty() {
        return String::new();
    }
    let header = format!("{} ({})", heading, cards.len());
    let visible: String = cards
        .iter()
        .take(MAX_HOST_CARDS_INLINE)
        .map(|c| render_host_card(&children.apply(c), base, email))
        .collect();
    if cards.len() <= MAX_HOST_CARDS_INLINE {
        return render_section(&header, &visible);
    }
    let hidden: String = cards
        .iter()
        .skip(MAX_HOST_CARDS_INLINE)
        .map(|c| render_host_card(&children.apply(c), base, email))
        .collect();
    let more = cards.len() - MAX_HOST_CARDS_INLINE;
    let inner = format!(
        r#"{visible}<details style="margin: 16px 0;"><summary style="cursor: pointer; display: inline-block; padding: 8px 16px; background-color: #ffffff; color: #2563eb; font-size: 13px; font-weight: 600; border: 1px solid #2563eb; border-radius: 6px; list-style: none;">Show {more} more hosts &#9662;</summary><div style="margin-top: 12px;">{hidden}</div></details>"#,
        visible = visible,
        more = more,
        hidden = hidden,
    );
    render_section(&header, &inner)
}

fn render_host_card(card: &AffectedHostCard, base: &str, email: &dyn Email) -> String {
    // Badge mirrors the per-tag glyph convention: a host that's listed
    // because its children changed has `Unchanged` status — the surrounding
    // section header carries the context, so no badge is shown.
    // Amber, not red: stale means "behind", not "broken" — the same split the
    // app's daemon status tags use (red = unreachable, amber = outdated). The
    // word carries the meaning unaided so the badge survives an image-blocking
    // client with no colour perception required.
    let badge = match card.status {
        EntityFreshness::New => Some(("+", "New", "#dcfce7", "#166534", "")),
        EntityFreshness::Stale => Some(("◷", "Stale", "#fef9c3", "#854d0e", "")),
        EntityFreshness::Current => None,
    }
    .map(|(glyph, title, bg, fg, extra)| {
        format!(
            r#"<span title="{title}" style="display: inline-block; min-width: 18px; padding: 2px 6px; font-size: 13px; font-weight: 700; text-align: center; border-radius: 3px; background-color: {bg}; color: {fg}; {extra}">{glyph}</span>"#,
        )
    })
    .unwrap_or_default();
    let host_href = email.with_utm(&format!("{base}/?modal=host-editor&id={}", card.host.id));
    let host_link = format!(
        r#"<a href="{href}" style="text-decoration: none; color: #1a1a1a;">{label}</a>"#,
        href = html_escape(&host_href),
        label = html_escape(&card.host.label),
    );

    // Split services into the non-container set + the Containers set,
    // mirroring HostCard.svelte. The Containers row only renders when the
    // host has at least one container service.
    let (containers, services): (Vec<_>, Vec<_>) =
        card.services.iter().partition(|s| s.is_container);

    let services_tags = tags_services(&services, card.host.id, base, email);
    let containerized_tags = tags_containerized_services(&containers, card.host.id, base, email);
    let ip_tags = tags_ips(&card.ip_addresses, card.host.id, base, email);
    let interface_tags = tags_interfaces(&card.interfaces, card.host.id, base, email);
    let port_tags = tags_ports(&card.ports, card.host.id, base, email);

    let mut rows = String::new();
    rows.push_str(&render_tag_row("Services", &services_tags));
    rows.push_str(&render_tag_row(
        "Containerized Services",
        &containerized_tags,
    ));
    rows.push_str(&render_tag_row("IP Addresses", &ip_tags));
    rows.push_str(&render_tag_row("Interfaces", &interface_tags));
    rows.push_str(&render_tag_row("Ports", &port_tags));

    render_card(
        &format!(
            r#"<div style="display: flex; align-items: center; justify-content: space-between;"><div style="font-size: 16px; font-weight: 600;">{host_link}</div>{badge}</div>"#,
        ),
        &rows,
    )
}

fn tags_ports(items: &[PortSummary], host_id: Uuid, base: &str, email: &dyn Email) -> Vec<TagItem> {
    let color = EntityDiscriminants::Port.color();
    items
        .iter()
        .map(|p| TagItem {
            label: p.label.clone(),
            color,
            status: p.status,
            href: Some(email.with_utm(&format!(
                "{base}/?modal=host-editor&id={host_id}&tab=ports&subEntityId={}",
                p.id
            ))),
            logo: None,
        })
        .collect()
}

fn tags_services(
    items: &[&ServiceSummary],
    _host_id: Uuid,
    base: &str,
    email: &dyn Email,
) -> Vec<TagItem> {
    let color = EntityDiscriminants::Service.color();
    items
        .iter()
        .map(|s| TagItem {
            label: s.name.clone(),
            color,
            status: s.status,
            href: Some(email.with_utm(&format!("{base}/?modal=service-editor&id={}", s.id))),
            logo: s
                .logo
                .and_then(|logo| InlineImage::logo(logo, LogoSize::Tag)),
        })
        .collect()
}

/// Containerised services get the UI's container concept colour
/// (`Concept::Virtualization`) so they read as a distinct concept on the
/// card without losing their service-ness.
fn tags_containerized_services(
    items: &[&ServiceSummary],
    _host_id: Uuid,
    base: &str,
    email: &dyn Email,
) -> Vec<TagItem> {
    let color = Concept::Virtualization.color();
    items
        .iter()
        .map(|s| TagItem {
            label: s.name.clone(),
            color,
            status: s.status,
            href: Some(email.with_utm(&format!("{base}/?modal=service-editor&id={}", s.id))),
            logo: s
                .logo
                .and_then(|logo| InlineImage::logo(logo, LogoSize::Tag)),
        })
        .collect()
}

fn tags_ips(
    items: &[IpAddressSummary],
    host_id: Uuid,
    base: &str,
    email: &dyn Email,
) -> Vec<TagItem> {
    let color = EntityDiscriminants::IPAddress.color();
    items
        .iter()
        .map(|ip| TagItem {
            label: ip.address.clone(),
            color,
            status: ip.status,
            href: Some(email.with_utm(&format!(
                "{base}/?modal=host-editor&id={host_id}&tab=ip-addresses&subEntityId={}",
                ip.id
            ))),
            logo: None,
        })
        .collect()
}

fn tags_interfaces(
    items: &[InterfaceSummary],
    host_id: Uuid,
    base: &str,
    email: &dyn Email,
) -> Vec<TagItem> {
    let color = EntityDiscriminants::Interface.color();
    items
        .iter()
        .map(|i| TagItem {
            label: i.label.clone(),
            color,
            status: i.status,
            href: Some(email.with_utm(&format!(
                "{base}/?modal=host-editor&id={host_id}&tab=interfaces&subEntityId={}",
                i.id
            ))),
            logo: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::digest::payload::HostSummary;
    use crate::server::shared::logos::Logo;
    use crate::server::sites::r#impl::DEFAULT_STALE_AFTER_HOURS;

    const BASE: &str = "https://app.example.test";

    fn payload() -> DiscoveryDigestPayload {
        DiscoveryDigestPayload {
            session_id: Uuid::nil(),
            site_id: Uuid::nil(),
            site_name: "HQ".to_string(),
            started_at: crate::server::shared::clock::now(),
            finished_at: crate::server::shared::clock::now(),
            stale_after_hours: DEFAULT_STALE_AFTER_HOURS,
            subnets_scanned: vec![],
            hosts_added: vec![],
            hosts_stale: vec![],
            hosts_changed: vec![],
            vlans_added: vec![],
            vlans_stale: vec![],
            recipients: vec![],
            discovery_id: Some(Uuid::new_v4()),
        }
    }

    fn render(payload: &DiscoveryDigestPayload) -> String {
        DiscoveryDigest {
            payload,
            base_url: BASE,
        }
        .body_html()
    }

    /// Every link in `html` that opens the run's historical view.
    fn run_links(html: &str) -> Vec<url::Url> {
        html.split("href=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            // The settings link is still a `{base_url}` template until `render_html` expands it.
            .filter_map(|href| url::Url::parse(&href.replace("&amp;", "&")).ok())
            .filter(|u| {
                u.query_pairs()
                    .any(|(k, v)| k == "modal" && v == "discovery-history-detail")
            })
            .collect()
    }

    fn query(url: &url::Url, key: &str) -> Option<String> {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    }

    fn new_host() -> AffectedHostCard {
        AffectedHostCard {
            host: HostSummary {
                id: Uuid::new_v4(),
                label: "printer".to_string(),
            },
            status: EntityFreshness::New,
            services: vec![],
            ip_addresses: vec![],
            interfaces: vec![],
            ports: vec![],
        }
    }

    /// The digest is sent only for a run that changed something on the network. A run's
    /// warnings are Issues, which the Issue emails cover, so they don't send one.
    #[test]
    fn only_a_run_that_changed_something_sends_a_digest() {
        let mut p = payload();
        assert!(!p.has_changes());
        p.hosts_added = vec![new_host()];
        assert!(p.has_changes());
    }

    #[test]
    fn the_open_scan_link_opens_the_run() {
        let mut p = payload();
        p.hosts_added = vec![new_host()];
        let links = run_links(&render(&p));
        assert!(!links.is_empty());
        for link in &links {
            assert_eq!(query(link, "id"), p.discovery_id.map(|id| id.to_string()));
            assert_eq!(link.fragment(), Some("discovery-history"));
            assert_eq!(query(link, "utm_source").as_deref(), Some("email"));
        }
    }

    #[test]
    fn a_digest_queued_without_the_run_id_renders_without_run_links() {
        let mut p = payload();
        p.discovery_id = None;
        p.hosts_added = vec![new_host()];
        let html = render(&p);
        assert!(run_links(&html).is_empty());
        assert!(!html.contains("discovery-history"));
    }

    #[test]
    fn site_names_are_escaped() {
        let mut p = payload();
        p.site_name = "<script>alert(1)</script>".to_string();
        let html = render(&p);
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn a_changed_host_card_shows_only_what_changed() {
        let host_id = Uuid::new_v4();
        let service = |name: &str, is_fresh: bool| ServiceSummary {
            id: Uuid::new_v4(),
            host_id,
            name: name.to_string(),
            is_container: false,
            logo: None,
            status: if is_fresh {
                EntityFreshness::New
            } else {
                EntityFreshness::Current
            },
            is_fresh,
        };
        let mut p = payload();
        p.hosts_changed = vec![AffectedHostCard {
            host: HostSummary {
                id: host_id,
                label: "nas".to_string(),
            },
            status: EntityFreshness::Current,
            services: vec![service("Plex", true), service("Samba", false)],
            ip_addresses: vec![],
            interfaces: vec![],
            ports: vec![],
        }];
        let html = render(&p);
        assert!(html.contains("Plex"));
        assert!(!html.contains("Samba"));
    }

    fn service_with_logo(host_id: Uuid, name: &str, logo: Option<Logo>) -> ServiceSummary {
        ServiceSummary {
            id: Uuid::new_v4(),
            host_id,
            name: name.to_string(),
            is_container: false,
            logo,
            status: EntityFreshness::New,
            is_fresh: true,
        }
    }

    /// Two logos with a rendered tag PNG.
    fn tag_logos() -> (Logo, Logo) {
        let mut logos = crate::server::email::logos::email_logos()
            .into_iter()
            .filter(|(_, size)| *size == LogoSize::Tag)
            .map(|(logo, _)| logo);
        (logos.next().unwrap(), logos.next().unwrap())
    }

    /// Each service's logo travels in the message, once per distinct logo however many tags show
    /// it, and the tags reference it by `cid:`.
    #[test]
    fn service_tag_logos_are_attached_once_each() {
        let (a, b) = tag_logos();
        let mut p = payload();
        let mut first = new_host();
        first.services = vec![
            service_with_logo(first.host.id, "One", Some(a)),
            service_with_logo(first.host.id, "Two", Some(b)),
        ];
        let mut second = new_host();
        second.services = vec![service_with_logo(second.host.id, "Three", Some(a))];
        p.hosts_added = vec![first, second];
        let email = DiscoveryDigest {
            payload: &p,
            base_url: BASE,
        };

        let body: Vec<String> = email
            .body_inline_images()
            .into_iter()
            .map(|i| i.content_id)
            .collect();
        let expected: Vec<String> = [a, b]
            .into_iter()
            .map(|logo| InlineImage::logo(logo, LogoSize::Tag).unwrap().content_id)
            .collect();
        assert_eq!(body, expected);

        let html = email.render_html(BASE, false);
        for cid in &expected {
            assert!(html.contains(&format!("cid:{cid}")), "no tag shows {cid}");
        }
        let all = email.inline_images();
        for cid in &expected {
            assert_eq!(all.iter().filter(|i| &i.content_id == cid).count(), 1);
        }
    }

    /// A service whose logo has no rendered PNG shows its tag without a logo, and nothing is
    /// attached for it.
    #[test]
    fn a_logo_without_a_png_leaves_the_tag_without_one() {
        use strum::IntoEnumIterator;
        let unrendered = Logo::iter()
            .find(|logo| InlineImage::logo(*logo, LogoSize::Tag).is_none())
            .expect("some logo has no tag-size PNG");
        let mut p = payload();
        let mut host = new_host();
        host.services = vec![service_with_logo(host.host.id, "Lonely", Some(unrendered))];
        p.hosts_added = vec![host];
        let email = DiscoveryDigest {
            payload: &p,
            base_url: BASE,
        };
        let html = email.body_html();
        assert!(html.contains("Lonely"));
        assert!(!html.contains("<img"));
        assert!(email.body_inline_images().is_empty());
    }
}

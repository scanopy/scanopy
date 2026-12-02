use uuid::Uuid;

use super::{
    Body, Content, Email, EmailCategory,
    components::{TagItem, render_card, render_status_tag, render_tag_bag},
    compose::html_escape,
    links,
};
use crate::server::{
    issues::types::IssuePriority,
    shared::{
        entities::EntityDiscriminants,
        types::metadata::{EntityMetadataProvider, TypeMetadataProvider},
    },
};

/// One Issue as the Issue email and the weekly digest show it: what is wrong, the entities it is
/// about, and the button that leads to its fix. What the fix takes is shown where it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueLine {
    /// The Issue type's name.
    pub name: &'static str,
    /// What the Issue is about, by name, for the subject line.
    pub about: String,
    /// What is wrong.
    pub sentence: String,
    pub priority: IssuePriority,
    /// The entities the Issue names, each a chip that opens it in the app.
    pub chips: Vec<IssueChip>,
    /// The label of the fix button on the Issue's row in the app.
    pub action: String,
    /// Where the fix button leads: the place the fix happens when the email can link it (the
    /// payment dialog, Billing or License settings), and the Issues tab otherwise.
    pub link: &'static str,
}

/// An entity an Issue names, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueChip {
    pub label: String,
    pub entity: EntityDiscriminants,
    pub id: Uuid,
}

impl IssueChip {
    /// The app link that opens the entity's own page. `None` for an entity with none.
    fn href(&self) -> Option<String> {
        let (tab, modal) = match self.entity {
            EntityDiscriminants::Daemon => ("daemons", "daemon-editor"),
            EntityDiscriminants::Site => ("sites", "site-editor"),
            EntityDiscriminants::Credential => ("credentials", "credential-editor"),
            EntityDiscriminants::Discovery => ("discovery-scans", "discovery-editor"),
            _ => return None,
        };
        Some(format!(
            "{{base_url}}/?modal={modal}&id={}&{{utm}}#{tab}",
            self.id
        ))
    }

    fn tag(&self) -> TagItem {
        TagItem {
            label: self.label.clone(),
            color: self.entity.color(),
            status: Default::default(),
            href: self.href(),
            logo_url: None,
        }
    }
}

/// `line` as a card: its name with its priority's status tag beside it, the entities it names,
/// what is wrong, and the button that leads to the fix on the Issues tab.
pub(super) fn issue_card(line: &IssueLine) -> String {
    let header = format!(
        r#"<div style="font-size: 16px; font-weight: 600; color: #1a1a1a;"><span style="vertical-align: middle; margin-right: 8px;">{}</span>{}</div>"#,
        html_escape(line.name),
        render_status_tag(line.priority.name(), line.priority.color()),
    );
    let chips: Vec<TagItem> = line.chips.iter().map(IssueChip::tag).collect();
    let about = if chips.is_empty() {
        format!(
            r#"<div style="font-size: 13px; color: #4b5563; margin: 0 0 8px 0;">{}</div>"#,
            html_escape(&line.about)
        )
    } else {
        format!(
            r#"<div style="margin: 0 0 8px 0;">{}</div>"#,
            render_tag_bag(&chips)
        )
    };
    let body = format!(
        r#"{about}<p style="margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #4a4a4a;">{}</p><a href="{}" style="color: #2563eb; font-size: 14px; font-weight: 600; text-decoration: none;">{} &rarr;</a>"#,
        html_escape(&line.sentence),
        line.link,
        html_escape(&line.action),
    );
    render_card(&header, &body)
}

/// The Issues that crossed their priority's email threshold in one hourly sweep, in one email per
/// organization.
pub struct IssueAlert<'a> {
    /// Never empty: the sweep sends no email when nothing crossed.
    pub issues: &'a [IssueLine],
}

impl Email for IssueAlert<'_> {
    fn subject(&self) -> String {
        match self.issues {
            [one] => format!("{}: {}", one.name, one.about),
            many => format!("{} Scanopy Issues need attention", many.len()),
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::IssueAlerts
    }

    fn campaign(&self) -> &'static str {
        "issue_alert"
    }

    fn body_html(&self) -> String {
        let (heading, intro) = match self.issues {
            [_] => (
                "An Issue Needs Attention",
                "This Issue in Scanopy needs attention:",
            ),
            _ => (
                "Issues Need Attention",
                "These Issues in Scanopy need attention:",
            ),
        };
        let cards: String = self.issues.iter().map(issue_card).collect();
        let content = Content::new()
            .heading(heading)
            .paragraph("Hi there,")
            .paragraph(intro)
            .raw(&cards);
        Body::new()
            .content(content)
            .cta(links::APP_ISSUES, "View Issues")
            .render()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn line(name: &'static str, about: &str, priority: IssuePriority) -> IssueLine {
        IssueLine {
            name,
            about: about.to_string(),
            sentence: "The daemon can't scan until its status is fixed.".to_string(),
            priority,
            chips: vec![IssueChip {
                label: about.to_string(),
                entity: EntityDiscriminants::Daemon,
                id: Uuid::nil(),
            }],
            action: "Upgrade daemon".to_string(),
            link: links::APP_ISSUES,
        }
    }

    /// One email lists every Issue it was given as a card, each with its priority, a chip that
    /// opens its entity, and a link to the Issues tab.
    #[test]
    fn the_email_lists_every_issue() {
        let issues = [
            line(
                "Daemon needs attention",
                "edge-01 on Head office",
                IssuePriority::Broken,
            ),
            line(
                "Scan didn't finish",
                "Office LAN on plant-02",
                IssuePriority::Broken,
            ),
            line("Site has no daemon", "Branch", IssuePriority::Degraded),
        ];
        let html = IssueAlert { issues: &issues }.body_html();
        for issue in &issues {
            assert!(html.contains(&issue.about), "{} missing", issue.about);
        }
        assert!(html.matches(links::APP_ISSUES).count() > issues.len());
        assert!(html.contains("modal=daemon-editor"));
        assert!(html.contains(IssuePriority::Degraded.name()));
        let (bg, _) = IssuePriority::Broken.color().email_tag_hex();
        assert!(html.contains(bg));
    }

    /// Names come from users, so they reach the HTML escaped.
    #[test]
    fn names_are_escaped() {
        let issues = [line(
            "Site has no daemon",
            "<script>alert(1)</script>",
            IssuePriority::Degraded,
        )];
        let html = IssueAlert { issues: &issues }.body_html();
        assert!(!html.contains("<script>"));
    }
}

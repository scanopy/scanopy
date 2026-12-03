use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{
    Body, Content, Email, EmailCategory, InlineImage,
    components::{TagItem, render_card, render_status_tag, render_tag_bag},
    compose::html_escape,
    links, tiled_header,
};
use crate::server::{
    issues::types::{DeadlineWindow, IssuePriority},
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
    /// What the Issue is about, by name, for the subject line. `None` for an Issue about the org
    /// or its server, whose name says it.
    pub about: Option<String>,
    /// What is wrong.
    pub sentence: String,
    /// The date something stops working, for a Deadline Issue, shown on its own line.
    pub deadline: Option<DateTime<Utc>>,
    pub priority: IssuePriority,
    /// The entities the Issue names, each a chip that opens it in the app.
    pub chips: Vec<IssueChip>,
    /// The label of the fix button on the Issue's row in the app.
    pub action: String,
    /// Where the fix button leads: the place the fix happens when the email can link it (the
    /// payment dialog, Billing or License settings), and the Issues tab otherwise.
    pub link: &'static str,
    /// The Issue type's row icon tile, as the Issues tab draws it. `None` for a pair with no
    /// rendered tile.
    pub tile: Option<InlineImage>,
}

impl IssueLine {
    /// The line's priority, with its date's window at send time for a Deadline Issue, which
    /// [`super::ScheduledEmail::for_alert`] reads.
    pub fn alert_tier(&self) -> (IssuePriority, Option<DeadlineWindow>) {
        let window = self
            .deadline
            .filter(|_| self.priority == IssuePriority::Deadline)
            .map(|deadline| DeadlineWindow::of(deadline, crate::server::shared::clock::now()));
        (self.priority, window)
    }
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
    let title = format!(
        r#"<div style="font-size: 16px; font-weight: 600; color: #1a1a1a;"><span style="vertical-align: middle; margin-right: 8px;">{}</span>{}</div>"#,
        html_escape(line.name),
        render_status_tag(line.priority.name(), line.priority.color()),
    );
    let header = tiled_header(line.tile.as_ref(), &title);
    let chips: Vec<TagItem> = line.chips.iter().map(IssueChip::tag).collect();
    // The about line stands in for chips, and an org Issue has neither: its sentence says it.
    let about = if !chips.is_empty() {
        format!(
            r#"<div style="margin: 0 0 8px 0;">{}</div>"#,
            render_tag_bag(&chips)
        )
    } else if let Some(about) = &line.about {
        format!(
            r#"<div style="font-size: 13px; color: #4b5563; margin: 0 0 8px 0;">{}</div>"#,
            html_escape(about)
        )
    } else {
        String::new()
    };
    let deadline = line
        .deadline
        .map(|date| {
            format!(
                r#"<div style="margin: 0 0 6px 0; font-size: 14px; font-weight: 600; color: {};">Deadline: {}</div>"#,
                line.priority.color().email_accent_hex(),
                date.format("%B %-d, %Y")
            )
        })
        .unwrap_or_default();
    let body = format!(
        r#"{about}{deadline}<p style="margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #4a4a4a;">{}</p><a href="{}" style="color: #2563eb; font-size: 14px; font-weight: 600; text-decoration: none;">{} &rarr;</a>"#,
        html_escape(&line.sentence),
        line.link,
        html_escape(&line.action),
    );
    render_card(&header, &body)
}

/// The Issues that crossed their priority's email threshold, in one email per organization.
pub struct IssueAlert<'a> {
    /// Never empty: the dispatcher sends no alert when nothing crossed.
    pub issues: &'a [IssueLine],
}

/// The subject an alert about `issues` takes: a lone Issue's name and what it is about, or a count.
pub(super) fn alert_subject(issues: &[IssueLine]) -> String {
    match issues {
        [one] => match &one.about {
            Some(about) => format!("{}: {about}", one.name),
            None => one.name.to_string(),
        },
        many => format!("{} Scanopy Issues need attention", many.len()),
    }
}

impl Email for IssueAlert<'_> {
    /// At the most urgent priority among its Issues.
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::for_alert(
            self.issues.iter().map(IssueLine::alert_tier),
        ))
    }

    fn subject(&self) -> String {
        alert_subject(self.issues)
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::IssueAlerts
    }

    fn campaign(&self) -> &'static str {
        "issue_alert"
    }

    fn inline_images(&self) -> Vec<InlineImage> {
        InlineImage::distinct(self.issues.iter().filter_map(|line| line.tile.as_ref()))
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
            about: Some(about.to_string()),
            sentence: "The daemon can't scan until its status is fixed.".to_string(),
            deadline: None,
            priority,
            chips: vec![IssueChip {
                label: about.to_string(),
                entity: EntityDiscriminants::Daemon,
                id: Uuid::nil(),
            }],
            action: "Upgrade daemon".to_string(),
            link: links::APP_ISSUES,
            tile: None,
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
                IssuePriority::Critical,
            ),
            line(
                "Scan didn't finish",
                "Office LAN on plant-02",
                IssuePriority::Critical,
            ),
            line("Site has no daemon", "Branch", IssuePriority::Degraded),
        ];
        let html = IssueAlert { issues: &issues }.body_html();
        for issue in &issues {
            let about = issue.about.as_deref().unwrap();
            assert!(html.contains(about), "{about} missing");
        }
        assert!(html.matches(links::APP_ISSUES).count() > issues.len());
        assert!(html.contains("modal=daemon-editor"));
        assert!(html.contains(IssuePriority::Degraded.name()));
        let (bg, _) = IssuePriority::Critical.color().email_tag_hex();
        assert!(html.contains(bg));
    }

    /// An Issue about the org names no entity, so its card states its sentence once with its
    /// deadline on its own line, and a lone one's subject is its name.
    #[test]
    fn an_org_issue_states_its_sentence_once() {
        let issues = [IssueLine {
            about: None,
            chips: Vec::new(),
            sentence: "The trial ends with no payment method on file to continue it.".to_string(),
            deadline: chrono::DateTime::from_timestamp(1_796_342_400, 0),
            ..line(
                "Trial ends with no payment method",
                "",
                IssuePriority::Deadline,
            )
        }];
        let email = IssueAlert { issues: &issues };
        assert_eq!(email.body_html().matches(&issues[0].sentence).count(), 1);
        assert_eq!(email.subject(), "Trial ends with no payment method");
        assert!(email.body_html().contains("Deadline: December 4, 2026"));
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

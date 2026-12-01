use super::{Body, Content, Email, EmailCategory, compose::html_escape, links};
use crate::server::{issues::types::IssuePriority, shared::types::metadata::TypeMetadataProvider};

/// One Issue as the Issue email and the weekly digest list it: what it is, what it is about, and
/// what clears it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueLine {
    /// The Issue type's name.
    pub name: &'static str,
    /// The daemon, scan, credential or site the Issue is about, by name.
    pub about: String,
    pub priority: IssuePriority,
    /// The fix sentence, with the date it names filled in.
    pub fix: String,
    /// The label of the fix button on the Issue's row in the app.
    pub action: String,
    /// A docs section for the fix.
    pub docs_url: Option<&'static str>,
    /// The command that prints the failed run's log lines on the daemon's host.
    pub log_command: Option<String>,
}

/// `line` appended to `content`: its name and subject, its fix, the log command when it has one,
/// and links to the Issues tab and the docs.
pub(super) fn issue_block(mut content: Content, line: &IssueLine) -> Content {
    content = content
        .paragraph(&format!(
            "<strong>{}</strong>: {} ({})",
            html_escape(line.name),
            html_escape(&line.about),
            line.priority.name()
        ))
        .paragraph(&html_escape(&line.fix));
    if let Some(command) = &line.log_command {
        content = content
            .paragraph("To see the run's log lines, run this on the daemon's host:")
            .code(command);
    }
    let mut actions = format!(
        r#"<a href="{}" style="color: #2563eb; font-weight: 500;">{}</a>"#,
        links::APP_ISSUES,
        html_escape(&line.action)
    );
    if let Some(docs_url) = line.docs_url {
        actions.push_str(&format!(
            r#" &middot; <a href="{}" style="color: #2563eb;">Read the docs</a>"#,
            html_escape(docs_url)
        ));
    }
    content.paragraph(&actions)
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
        let content = self.issues.iter().fold(
            Content::new()
                .heading(heading)
                .paragraph("Hi there,")
                .paragraph(intro),
            issue_block,
        );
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
            priority,
            fix: "Install the current release on the daemon's machine.".to_string(),
            action: "Upgrade daemon".to_string(),
            docs_url: Some("https://scanopy.net/docs/setting-up-daemons/upgrading-daemons/"),
            log_command: None,
        }
    }

    /// One email lists every Issue it was given, each linked to the Issues tab.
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

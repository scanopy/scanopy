use strum::IntoEnumIterator;

use super::{Body, Content, Email, EmailCategory, IssueLine, issue_alert::issue_block, links};
use crate::server::{issues::types::IssuePriority, shared::types::metadata::TypeMetadataProvider};

/// The weekly summary of an organization's open Issues, most urgent priority first.
pub struct IssueDigest<'a> {
    /// Never empty: a week with no open Issue sends no digest.
    pub issues: &'a [IssueLine],
}

impl Email for IssueDigest<'_> {
    fn subject(&self) -> String {
        match self.issues.len() {
            1 => "1 open Scanopy Issue this week".to_string(),
            n => format!("{n} open Scanopy Issues this week"),
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::IssueAlerts
    }

    fn campaign(&self) -> &'static str {
        "issue_digest"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Your Open Issues")
            .paragraph("Hi there,")
            .paragraph("Here are the Issues open in Scanopy this week, most urgent first.");
        for priority in IssuePriority::iter() {
            let lines: Vec<&IssueLine> = self
                .issues
                .iter()
                .filter(|line| line.priority == priority)
                .collect();
            if lines.is_empty() {
                continue;
            }
            content = content
                .subheading(&format!("{} ({})", priority.name(), lines.len()))
                .fine_print(priority.description());
            content = lines.into_iter().fold(content, issue_block);
        }
        Body::new()
            .content(content)
            .cta(links::APP_ISSUES, "View Issues")
            .render()
    }
}

#[cfg(test)]
mod tests {
    use super::super::issue_alert::tests::line;
    use super::*;

    /// The digest groups its Issues by priority, Broken first, whatever order it was given.
    #[test]
    fn the_digest_groups_by_priority_most_urgent_first() {
        let issues = [
            line(
                "Review unconfirmed hosts",
                "12 hosts on Head office",
                IssuePriority::Improvement,
            ),
            line(
                "Daemon needs attention",
                "edge-03 on Plant",
                IssuePriority::Deadline,
            ),
            line(
                "Daemon needs attention",
                "edge-01 on Head office",
                IssuePriority::Broken,
            ),
        ];
        let html = IssueDigest { issues: &issues }.body_html();
        let at = |about: &str| html.find(about).expect("listed");
        assert!(at("edge-01 on Head office") < at("edge-03 on Plant"));
        assert!(at("edge-03 on Plant") < at("12 hosts on Head office"));
        assert!(!html.contains(IssuePriority::Degraded.description()));
    }
}

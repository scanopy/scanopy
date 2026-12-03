use strum::IntoEnumIterator;

use super::{
    Body, Content, Email, EmailCategory, IssueLine,
    components::{BannerCount, render_count_banner},
    issue_alert::issue_card,
    links,
};
use crate::server::{
    issues::types::IssuePriority,
    shared::types::metadata::{EntityMetadataProvider, TypeMetadataProvider},
};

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
        EmailCategory::IssueDigest
    }

    fn campaign(&self) -> &'static str {
        "issue_digest"
    }

    fn body_html(&self) -> String {
        let of = |priority: IssuePriority| -> Vec<&IssueLine> {
            self.issues
                .iter()
                .filter(|line| line.priority == priority)
                .collect()
        };
        let counts: Vec<BannerCount> = IssuePriority::iter()
            .map(|priority| BannerCount {
                count: of(priority).len(),
                label: priority.name(),
                color: Some(priority.color()),
            })
            .collect();
        // One run of cards, most urgent first. Each card's status tag names its priority.
        let cards: String = IssuePriority::iter().flat_map(of).map(issue_card).collect();
        let content = Content::new()
            .heading("Your Open Issues")
            .paragraph("Hi there,")
            .paragraph("Here are the Issues open in Scanopy this week, most urgent first.")
            .raw(&render_count_banner(&counts))
            .raw(&cards);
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

    /// The digest groups its Issues by priority, Critical first, whatever order it was given, under
    /// a count of each priority, and leaves out a priority with none open.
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
                IssuePriority::Critical,
            ),
        ];
        let html = IssueDigest { issues: &issues }.body_html();
        let at = |about: &str| html.find(about).expect("listed");
        assert!(at("edge-01 on Head office") < at("edge-03 on Plant"));
        assert!(at("edge-03 on Plant") < at("12 hosts on Head office"));
        assert!(!html.contains(IssuePriority::Degraded.name()));
    }
}

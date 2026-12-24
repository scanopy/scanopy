use strum::IntoEnumIterator;

use super::{
    Body, Content, Email, EmailCategory, InlineImage, IssueLine,
    components::{BannerCount, render_count_banner, render_section},
    issue_alert::{alert_preview, alert_subject, priority_sections},
    links,
};
use crate::server::{
    issues::types::IssuePriority,
    shared::types::metadata::{EntityMetadataProvider, TypeMetadataProvider},
};

/// The weekly summary of an organization's open Issues, most urgent priority first. When an alert
/// is due in the same pass, the digest carries it: its Issues lead under "Needs attention".
pub struct IssueDigest<'a> {
    /// The Issues an alert reports, listed first. Empty for a plain digest.
    pub attention: &'a [IssueLine],
    /// The org's other open Issues. Never empty when `attention` is: a week with no open Issue
    /// sends no digest.
    pub issues: &'a [IssueLine],
}

impl Email for IssueDigest<'_> {
    /// A digest carrying an alert goes at the alert's priority.
    fn delivery(&self) -> super::Delivery {
        if self.attention.is_empty() {
            super::Delivery::Scheduled(super::ScheduledEmail::IssueDigest)
        } else {
            super::Delivery::Scheduled(super::ScheduledEmail::for_alert(
                self.attention.iter().map(IssueLine::alert_tier),
            ))
        }
    }

    fn subject(&self) -> String {
        if !self.attention.is_empty() {
            return alert_subject(self.attention);
        }
        match self.issues.len() {
            1 => "1 open Scanopy Issue this week".to_string(),
            n => format!("{n} open Scanopy Issues this week"),
        }
    }

    /// Under the alerts' category when it carries one, so turning off the digest doesn't drop an
    /// alert. The dispatcher sends a recipient who turned alerts off the plain digest instead.
    fn preview(&self) -> String {
        if !self.attention.is_empty() {
            return alert_preview(self.attention);
        }
        match self.issues.first() {
            Some(IssueLine {
                name,
                about: Some(about),
                ..
            }) => format!("Most urgent: {name} ({about})"),
            Some(first) => format!("Most urgent: {}", first.name),
            None => "No open Issues this week.".to_string(),
        }
    }

    fn category(&self) -> EmailCategory {
        if self.attention.is_empty() {
            EmailCategory::IssueDigest
        } else {
            EmailCategory::IssueAlerts
        }
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        "issue_digest"
    }

    fn body_inline_images(&self) -> Vec<InlineImage> {
        InlineImage::distinct(
            self.attention
                .iter()
                .chain(self.issues)
                .filter_map(|line| line.tile.as_ref()),
        )
    }

    fn body_html(&self) -> String {
        let all = || self.attention.iter().chain(self.issues);
        let counts: Vec<BannerCount> = IssuePriority::iter()
            .map(|priority| BannerCount {
                count: all().filter(|line| line.priority == priority).count(),
                label: priority.name(),
                color: Some(priority.color()),
            })
            .collect();
        // A heading per priority, most urgent first, over its cards in the Issues tab's order.
        let cards = priority_sections(self.issues);
        let mut content = Content::new()
            .heading("Your Open Issues")
            .paragraph("Hi there,")
            .paragraph("Here are the Issues open in Scanopy this week, most urgent first.")
            .raw(&render_count_banner(&counts));
        if !self.attention.is_empty() {
            let attention = priority_sections(self.attention);
            content = content.raw(&render_section("Needs attention", &attention));
            if !cards.is_empty() {
                content = content.raw(&render_section("Also open", &cards));
            }
        } else {
            content = content.raw(&cards);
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
    use crate::server::issues::types::IssueCategory;

    /// The digest lists its Issues under a heading per priority, Critical first, whatever order it
    /// was given, each heading over its own cards, and leaves out a priority with none open. Cards
    /// carry no category tag.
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
        let html = IssueDigest {
            attention: &[],
            issues: &issues,
        }
        .body_html();
        let at = |text: &str| html.find(text).unwrap_or_else(|| panic!("{text} missing"));
        let heading = |priority: IssuePriority| format!("{} &middot; 1", priority.name());
        let order = [
            at(&heading(IssuePriority::Critical)),
            at("edge-01 on Head office"),
            at(&heading(IssuePriority::Deadline)),
            at("edge-03 on Plant"),
            at(&heading(IssuePriority::Improvement)),
            at("12 hosts on Head office"),
        ];
        assert!(order.is_sorted(), "{order:?}");
        assert!(!html.contains(IssuePriority::Degraded.name()));
        assert!(!html.contains(IssueCategory::Daemons.name()));
    }

    /// A digest carrying an alert lists the alert's Issues first, ahead of a more urgent Issue
    /// that is only open, and is sent under the alerts' category.
    #[test]
    fn a_digest_carrying_an_alert_leads_with_it() {
        let attention = [line(
            "Site has no daemon",
            "Branch",
            IssuePriority::Degraded,
        )];
        let issues = [line(
            "Daemon needs attention",
            "edge-01 on Head office",
            IssuePriority::Critical,
        )];
        let email = IssueDigest {
            attention: &attention,
            issues: &issues,
        };
        let html = email.body_html();
        assert!(html.find("Branch").unwrap() < html.find("edge-01 on Head office").unwrap());
        assert_eq!(email.category(), EmailCategory::IssueAlerts);
    }
}

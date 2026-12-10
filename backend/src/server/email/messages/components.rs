//! HTML pieces the digest emails share: entity chips, chip bags, section headings, count banners
//! and cards. Each takes plain values and returns inline-styled HTML, since mail clients drop
//! stylesheets.

use super::{InlineImage, compose::html_escape};
use crate::server::email::logos::LogoSize;
use crate::server::{digest::payload::EntityFreshness, shared::types::Color};

/// Inline tag bags expand at 10 items.
pub(super) const MAX_TAG_ITEMS_INLINE: usize = 10;

/// Carrier for a single tag chip — entity color stays bound to the
/// discriminant; status is encoded with glyph + strikethrough, never with
/// color.
pub(super) struct TagItem {
    pub label: String,
    pub color: Color,
    pub status: EntityFreshness,
    pub href: Option<String>,
    /// The logo ahead of the label, sent with the message as an inline image.
    pub logo: Option<InlineImage>,
}

/// Render a single tag chip. Background/text color come from the entity
/// type. Status is conveyed by the prefix glyph + (for Missing) strike-
/// through on the label. When `href` is `Some` the entire chip becomes a
/// clickable anchor that opens the corresponding modal in the app.
pub(super) fn render_tag(tag: &TagItem) -> String {
    let (bg, fg) = tag.color.email_tag_hex();
    // No strikethrough for stale: it reads as "removed", and the only claim we
    // make is "not observed within this site's window". Italic carries the
    // softer meaning and survives every mail client.
    let (prefix, label_style) = match tag.status {
        EntityFreshness::New => ("+ ", ""),
        EntityFreshness::Stale => ("◷ ", "font-style: italic;"),
        EntityFreshness::Current => ("", ""),
    };
    // The span carries the alignment and gap: some clients drop an `<img>`'s style but keep a
    // span's, and the logo then sits on the baseline against the label.
    let logo = tag.logo.as_ref().map_or_else(String::new, |image| {
        format!(
            r#"<span style="display: inline-block; vertical-align: middle; margin-right: 4px; line-height: 0;">{}</span>"#,
            image.logo_html(LogoSize::Tag, "", "")
        )
    });
    let chip = format!(
        r#"<span style="display: inline-block; padding: 3px 10px; margin: 2px 4px 2px 0; border-radius: 12px; background-color: {bg}; color: {fg}; font-size: 13px; line-height: 1.4; white-space: nowrap;">{prefix}{logo}<span style="{label_style}">{label}</span></span>"#,
        bg = bg,
        fg = fg,
        prefix = prefix,
        logo = logo,
        label_style = label_style,
        label = html_escape(&tag.label),
    );
    match &tag.href {
        Some(href) if !href.is_empty() => format!(
            r#"<a href="{href}" style="text-decoration: none; color: inherit;">{chip}</a>"#,
            href = html_escape(href),
            chip = chip,
        ),
        _ => chip,
    }
}

/// Wrap-inline tag bag. Up to `MAX_TAG_ITEMS_INLINE` tags render visible;
/// remaining items live inside a `<details>` whose `<summary>` reads
/// "Show N more".
pub(super) fn render_tag_bag(tags: &[TagItem]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let visible: String = tags
        .iter()
        .take(MAX_TAG_ITEMS_INLINE)
        .map(render_tag)
        .collect();
    if tags.len() <= MAX_TAG_ITEMS_INLINE {
        return visible;
    }
    let hidden: String = tags
        .iter()
        .skip(MAX_TAG_ITEMS_INLINE)
        .map(render_tag)
        .collect();
    let more = tags.len() - MAX_TAG_ITEMS_INLINE;
    format!(
        r#"{visible}<details style="margin: 4px 0 0 0;"><summary style="cursor: pointer; font-size: 12px; color: #2563eb;">Show {more} more</summary><div style="margin-top: 6px;">{hidden}</div></details>"#,
        visible = visible,
        more = more,
        hidden = hidden,
    )
}

pub(super) fn render_section(heading: &str, body_html: &str) -> String {
    format!(
        r#"<h2 style="margin: 24px 0 8px 0; font-size: 16px; font-weight: 600; color: #1a1a1a;">{}</h2>{}"#,
        html_escape(heading),
        body_html,
    )
}

/// A group's heading, in its color over a rule of that color, with how many it holds: the
/// cards under it, up to the next heading, belong to it.
pub(super) fn render_group_heading(label: &str, count: usize, color: Color) -> String {
    let accent = color.email_accent_hex();
    format!(
        r#"<div style="margin: 24px 0 12px 0; padding: 0 0 6px 0; border-bottom: 2px solid {accent}; font-size: 13px; font-weight: 700; letter-spacing: 0.05em; text-transform: uppercase; color: {accent};">{} &middot; {count}</div>"#,
        html_escape(label),
    )
}

/// One count of a banner: the number, its label, and the color it is drawn in. `None` draws it in
/// the body's text color.
pub(super) struct BannerCount<'a> {
    pub count: usize,
    pub label: &'a str,
    pub color: Option<Color>,
}

/// Counts in a row, above the sections that list them. Only the counts that are not zero; no
/// banner at all when every one is.
pub(super) fn render_count_banner(counts: &[BannerCount]) -> String {
    let inner: String = counts
        .iter()
        .filter(|c| c.count > 0)
        .map(|c| {
            let color = c.color.map_or("#1a1a1a", |color| color.email_accent_hex());
            format!(
                r#"<td style="padding: 8px 12px; vertical-align: top;"><div style="font-size: 22px; font-weight: 700; color: {color}; line-height: 1.2;">{}</div><div style="font-size: 12px; color: #6b7280;">{}</div></td>"#,
                c.count,
                html_escape(c.label),
            )
        })
        .collect();
    if inner.is_empty() {
        return String::new();
    }
    format!(
        r#"<table role="presentation" style="width: 100%; border-collapse: collapse; margin: 16px 0; background-color: #f9fafb; border-radius: 6px;"><tr>{inner}</tr></table>"#,
    )
}

/// A white bordered card: `header_html` on top, `body_html` under it.
pub(super) fn render_card(header_html: &str, body_html: &str) -> String {
    format!(
        r#"<div style="margin: 0 0 16px 0; padding: 14px; background-color: #ffffff; border: 1px solid #e5e7eb; border-radius: 8px;"><div style="margin: 0 0 10px 0;">{header_html}</div>{body_html}</div>"#,
    )
}

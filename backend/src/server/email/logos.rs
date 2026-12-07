//! The logos the emails embed. `make generate-fixtures` renders each logo in
//! [`email_logos`] to a PNG at twice its display size (`ui/scripts/generate-email-icons.js`, from
//! the `email-logos.json` fixture), named [`file_name`], and the binary carries the folder.

use std::borrow::Cow;

use rust_embed::Embed;
use serde::Serialize;

use crate::server::services::definitions::ServiceDefinitionRegistry;
use crate::server::services::r#impl::definitions::ServiceDefinition;
use crate::server::shared::logos::Logo;

#[derive(Embed)]
#[folder = "src/server/email/logos"]
struct Logos;

/// Where an email draws a logo, which sets its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogoSize {
    /// Ahead of a service's name in a digest tag, 14px square.
    Tag,
    /// The Scanopy logo atop every email, 80px square.
    Header,
    /// A community link in every email's footer, 24px high at its own width.
    Social,
}

impl LogoSize {
    /// The height it displays at, in CSS pixels.
    pub fn display_height(self) -> u32 {
        match self {
            Self::Tag => 14,
            Self::Header => 80,
            Self::Social => 24,
        }
    }

    /// The PNG's height: twice the display height, for high-density screens.
    pub fn png_height(self) -> u32 {
        self.display_height() * 2
    }

    /// Whether it fills a square box, or keeps its own width.
    pub fn is_square(self) -> bool {
        !matches!(self, Self::Social)
    }
}

/// `Docker` at [`LogoSize::Tag`] is `Docker-28.png`.
pub fn file_name(logo: Logo, size: LogoSize) -> String {
    let id: &'static str = logo.into();
    format!("{id}-{}.png", size.png_height())
}

/// The rendered PNG for `logo` at `size`. `None` when none was rendered, and the email then shows
/// its line without the logo.
pub fn logo_png(logo: Logo, size: LogoSize) -> Option<Cow<'static, [u8]>> {
    Logos::get(&file_name(logo, size)).map(|file| file.data)
}

/// The header and footer logos every email shows, in the order the layout draws them.
pub const CHROME_LOGOS: [(Logo, LogoSize); 3] = [
    (Logo::Scanopy, LogoSize::Header),
    (Logo::Discord, LogoSize::Social),
    (Logo::GitHub, LogoSize::Social),
];

/// Every logo an email can draw: the header and footer logos, and each service definition's logo
/// at tag size, without repeats, sorted by file name.
pub fn email_logos() -> Vec<(Logo, LogoSize)> {
    let tags = ServiceDefinitionRegistry::all_service_definitions()
        .into_iter()
        .filter_map(|s| s.logo())
        .map(|logo| (logo, LogoSize::Tag));
    let mut all: Vec<(Logo, LogoSize)> = CHROME_LOGOS.into_iter().chain(tags).collect();
    all.sort_by_key(|(logo, size)| file_name(*logo, *size));
    all.dedup();
    all
}

/// One PNG for the generator to render, as `email-logos.json` lists it.
#[derive(Debug, Serialize)]
pub struct EmailLogoEntry {
    /// The PNG's name in `backend/src/server/email/logos/`.
    pub file: String,
    /// The light-theme file the UI serves, under `ui/static`.
    pub source: String,
    /// The PNG's height in pixels.
    pub height: u32,
    /// Fit into a `height` square, or keep the source's aspect at `height`.
    pub square: bool,
}

/// [`email_logos`] for `email-logos.json`.
pub fn email_logo_entries() -> Vec<EmailLogoEntry> {
    email_logos()
        .into_iter()
        .map(|(logo, size)| EmailLogoEntry {
            file: file_name(logo, size),
            source: logo.path(),
            height: size.png_height(),
            square: size.is_square(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `make generate-fixtures` rendered every logo an email can draw, so none goes out missing
    /// for a stale folder. The renderer can't decode WebP, so a logo whose file is WebP (whatever
    /// its extension) has no PNG and its tag shows without it.
    #[test]
    fn every_email_logo_is_rendered() {
        let static_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/static");
        let is_webp = |logo: Logo| {
            std::fs::read(static_dir.join(logo.path().trim_start_matches('/')))
                .is_ok_and(|bytes| bytes.starts_with(b"RIFF"))
        };
        let missing: Vec<String> = email_logos()
            .into_iter()
            .filter(|(logo, _)| !is_webp(*logo))
            .filter(|(logo, size)| logo_png(*logo, *size).is_none())
            .map(|(logo, size)| file_name(logo, size))
            .collect();
        assert!(
            missing.is_empty(),
            "No PNG for {missing:?}. Run `make generate-fixtures` and commit backend/src/server/email/logos/."
        );
    }

    /// The folder holds only what `email_logos` names, so a dropped service's logo goes with it.
    #[test]
    fn rendered_logos_are_all_used() {
        let expected: Vec<String> = email_logos()
            .into_iter()
            .map(|(logo, size)| file_name(logo, size))
            .collect();
        let stray: Vec<String> = Logos::iter()
            .map(|f| f.to_string())
            .filter(|f| !expected.contains(f))
            .collect();
        assert!(stray.is_empty(), "Stray email logos: {stray:?}");
    }
}

//! The row icon tiles the emails embed. `make generate-fixtures` renders one PNG per icon and
//! color pair the setup-item and Issue-type metadata use (`ui/scripts/generate-email-icons.js`),
//! named `{icon}-{color}.png`, and the binary carries the folder.

use std::borrow::Cow;

use rust_embed::Embed;

use crate::server::shared::types::{Color, Icon};

#[derive(Embed)]
#[folder = "src/server/email/icons"]
struct Tiles;

/// The tile file for `icon` on `color`: `share-2` on Pink is `share-2-pink.png`.
fn file_name(icon: Icon, color: Color) -> String {
    format!("{icon}-{}.png", color.to_string().to_lowercase())
}

/// The PNG tile for `icon` on `color`, 80x80 for 40px display. `None` when no tile was rendered
/// for the pair, and the email then shows the line without one.
pub fn tile_png(icon: Icon, color: Color) -> Option<Cow<'static, [u8]>> {
    Tiles::get(&file_name(icon, color)).map(|file| file.data)
}

/// The PNG for a plain icon (no tile), 32x32 for 16px display: `clipboard-list` is
/// `glyph-clipboard-list.png`. `None` when no glyph was rendered for it.
pub fn glyph_png(icon: &str) -> Option<Cow<'static, [u8]>> {
    Tiles::get(&format!("glyph-{icon}.png")).map(|file| file.data)
}

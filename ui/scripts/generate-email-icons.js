#!/usr/bin/env node
/**
 * Renders the row icon tiles the emails embed: one PNG per icon and color pair that the
 * setup-item and Issue-type metadata use, drawn as SetupListRow.svelte and the Issues table draw
 * the tile (the color's light background, the Lucide icon in its icon color). Each PNG is 80x80,
 * for 40px display. Writes the PNGs to backend/src/server/email/icons/ and icons.rs, the match
 * from (Icon, Color) to the bytes, next to that folder.
 *
 * Reads the fixtures `make generate-fixtures` writes, so it runs after them.
 */

import { readFileSync, writeFileSync, readdirSync, rmSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Resvg } from '@resvg/resvg-js';
import colors from 'tailwindcss/colors';

const UI = join(dirname(fileURLToPath(import.meta.url)), '..');
const DATA = join(UI, 'src/lib/data');
const ICONS = join(UI, 'node_modules/@lucide/svelte/dist/icons');
const STYLING = join(UI, 'src/lib/shared/utils/styling.ts');
const OUT_DIR = join(UI, '../backend/src/server/email/icons');
const OUT_RS = join(UI, '../backend/src/server/email/icons.rs');

/** Pixel size of the PNG: twice the 40px tile, for high-density screens. */
const SIZE = 80;
/** The tile's corner radius (rounded-lg at 40px) and the icon's size (h-5 w-5), at 2x. */
const RADIUS = 16;
const ICON = 40;

/** Every icon and color pair the setup-item and Issue-type fixtures name. */
function pairs() {
	const seen = new Map();
	for (const file of ['setup-items.json', 'issue-types.json']) {
		for (const entry of JSON.parse(readFileSync(join(DATA, file), 'utf8'))) {
			// The fixtures name an icon as serde writes it (`share2`); the Rust `Icon`'s Display and
			// the Lucide file name hyphenate digits (`share-2`), and icons.rs matches on Display.
			const icon = entry.icon.replace(/([a-z])(\d)/g, '$1-$2');
			seen.set(`${icon}|${entry.color}`, { icon, color: entry.color });
		}
	}
	return [...seen.values()].sort((a, b) =>
		`${a.icon}|${a.color}`.localeCompare(`${b.icon}|${b.color}`)
	);
}

/**
 * The light background and icon shades COLOR_MAP gives `color` (`bg-blue-200`, `text-blue-600`),
 * read from styling.ts so the email tile matches the app's.
 */
function shades(color) {
	const source = readFileSync(STYLING, 'utf8');
	const block = source.match(new RegExp(`\\n\\t${color}: \\{([^}]*)\\}`));
	if (!block) throw new Error(`No COLOR_MAP entry for ${color}`);
	const shade = (field, prefix) => {
		const m = block[1].match(new RegExp(`${field}: '${prefix}-(\\w+)-(\\d+)`));
		if (!m) throw new Error(`No ${field} shade for ${color}`);
		return colors[m[1]][m[2]];
	};
	return { bg: toHex(shade('bg', 'bg')), icon: toHex(shade('icon', 'text')) };
}

/** A Tailwind 4 `oklch(L% C H)` color as `#rrggbb`, which the rasterizer reads. */
function toHex(value) {
	if (value.startsWith('#')) return value;
	const m = value.match(/oklch\(([\d.]+)% ([\d.]+) ([\d.]+)\)/);
	if (!m) throw new Error(`Unreadable color ${value}`);
	const l = Number(m[1]) / 100;
	const c = Number(m[2]);
	const h = (Number(m[3]) * Math.PI) / 180;
	const a = c * Math.cos(h);
	const b = c * Math.sin(h);
	const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
	const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
	const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
	const linear = [
		4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
		-1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
		-0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_
	];
	return (
		'#' +
		linear
			.map((v) => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055))
			.map((v) =>
				Math.round(Math.min(1, Math.max(0, v)) * 255)
					.toString(16)
					.padStart(2, '0')
			)
			.join('')
	);
}

/**
 * The Lucide icon's SVG elements. A renamed icon's file re-exports its new one.
 */
function iconNodes(name) {
	const reexport = readFileSync(join(ICONS, `${name}.js`), 'utf8').match(
		/from "\.\/([\w-]+\.svelte)"/
	);
	if (!reexport) throw new Error(`No Lucide icon ${name}`);
	const svelte = readFileSync(join(ICONS, reexport[1]), 'utf8');
	const data = svelte.match(/__iconData = (\{.*\});/);
	if (!data) throw new Error(`No icon data in ${reexport[1]}`);
	return JSON.parse(data[1]).node;
}

function element([tag, attrs]) {
	const pairs = Object.entries(attrs)
		.map(([k, v]) => `${k}="${String(v).replace(/"/g, '&quot;')}"`)
		.join(' ');
	return `<${tag} ${pairs}/>`;
}

function tileSvg(icon, color) {
	const { bg, icon: stroke } = shades(color);
	const offset = (SIZE - ICON) / 2;
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}">
<rect width="${SIZE}" height="${SIZE}" rx="${RADIUS}" fill="${bg}"/>
<svg x="${offset}" y="${offset}" width="${ICON}" height="${ICON}" viewBox="0 0 24 24" fill="none" stroke="${stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
${iconNodes(icon).map(element).join('\n')}
</svg>
</svg>`;
}

/** `share-2` and `Pink` as `share-2-pink.png`. */
function fileName({ icon, color }) {
	return `${icon}-${color.toLowerCase()}.png`;
}

function main() {
	const all = pairs();
	mkdirSync(OUT_DIR, { recursive: true });
	for (const file of readdirSync(OUT_DIR)) {
		if (file.endsWith('.png')) rmSync(join(OUT_DIR, file));
	}
	for (const pair of all) {
		const png = new Resvg(tileSvg(pair.icon, pair.color)).render().asPng();
		writeFileSync(join(OUT_DIR, fileName(pair)), png);
	}

	// Laid out as rustfmt lays it out, so `make format` leaves the file as written.
	const arms = all
		.map((pair) => {
			const pattern = `("${pair.icon}", Color::${pair.color})`;
			const bytes = `Some(include_bytes!("icons/${fileName(pair)}"))`;
			const line = `        ${pattern} => ${bytes},`;
			return line.length <= 100 ? line : `        ${pattern} => {\n            ${bytes}\n        }`;
		})
		.join('\n');
	writeFileSync(
		OUT_RS,
		`//! The row icon tiles the emails embed, rendered by \`ui/scripts/generate-email-icons.js\` from
//! the setup-item and Issue-type metadata. Generated by \`make generate-fixtures\`: don't edit.

use crate::server::shared::types::{Color, Icon};

/// The PNG tile for \`icon\` on \`color\`, 80x80 for 40px display. \`None\` for a pair no setup
/// item or Issue type uses.
pub fn tile_png(icon: Icon, color: Color) -> Option<&'static [u8]> {
    match (icon.to_string().as_str(), color) {
${arms}
        _ => None,
    }
}
`
	);
	console.log(`Wrote ${all.length} email icon tiles`);
}

main();

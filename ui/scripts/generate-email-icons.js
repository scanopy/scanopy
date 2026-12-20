#!/usr/bin/env node
/**
 * Renders the row icon tiles the emails embed: one PNG per icon and color pair that the
 * setup-item and Issue-type metadata use, drawn as SetupListRow.svelte and the Issues table draw
 * the tile (the color's light background, the Lucide icon in its icon color). Each PNG is 80x80,
 * for 40px display. Writes them to
 * backend/src/server/email/icons/ as `{icon}-{color}.png`, the name icons.rs looks up.
 *
 * Also renders the logos the emails embed (`renderLogos`).
 *
 * Reads the fixtures `make generate-fixtures` writes, so it runs after them.
 *
 * Renders only the PNGs whose source changed since the last run (build-cache.js): a tile keys on
 * its SVG, a logo on its source file and size, and both on this script and the resvg version.
 * `--force` renders all of them.
 */

import { readFileSync, readdirSync, rmSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Resvg } from '@resvg/resvg-js';
import colors from 'tailwindcss/colors';
import { fingerprint, packageVersion, stepRecord } from './build-cache.js';

const UI = join(dirname(fileURLToPath(import.meta.url)), '..');
const DATA = join(UI, 'src/lib/data');
const ICONS = join(UI, 'node_modules/@lucide/svelte/dist/icons');
const STYLING = join(UI, 'src/lib/shared/utils/styling.ts');
const OUT_DIR = join(UI, '../backend/src/server/email/icons');
const LOGO_DIR = join(UI, '../backend/src/server/email/logos');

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
			// the Lucide file name hyphenate digits (`share-2`), and icons.rs looks the file up by Display.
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

/**
 * Icons drawn without a tile, at 16px in the email: the Inline* callouts' title icons, in the
 * light theme's text color for that callout (`text-secondary`, app.css). Named `glyph-{icon}.png`,
 * the name icons.rs looks up.
 */
const GLYPHS = [{ icon: 'clipboard-list', color: '#334155' }];
const GLYPH = 32;

function glyphSvg(icon, color) {
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${GLYPH}" height="${GLYPH}" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
${iconNodes(icon).map(element).join('\n')}
</svg>`;
}

/** `share-2` and `Pink` as `share-2-pink.png`. */
function fileName({ icon, color }) {
	return `${icon}-${color.toLowerCase()}.png`;
}

/**
 * What every PNG here depends on besides its own source: this script (the sizes, colors and
 * wrapper SVGs it builds) and the rasterizer.
 */
const RENDERER = fingerprint(
	readFileSync(fileURLToPath(import.meta.url)),
	packageVersion('@resvg/resvg-js')
);

/** Removes the PNGs in `dir` that no output in `wanted` names, and returns how many. */
function prune(dir, wanted) {
	const keep = new Set(wanted);
	let removed = 0;
	for (const file of readdirSync(dir)) {
		if (file.endsWith('.png') && !keep.has(join(dir, file))) {
			rmSync(join(dir, file));
			removed++;
		}
	}
	return removed;
}

/** Renders the tiles whose SVG changed since the last run. */
function renderTiles(record) {
	const all = pairs();
	mkdirSync(OUT_DIR, { recursive: true });
	const outputs = all.map((pair) => join(OUT_DIR, fileName(pair)));
	const glyphOutputs = GLYPHS.map(({ icon }) => join(OUT_DIR, `glyph-${icon}.png`));
	const removed = prune(OUT_DIR, [...outputs, ...glyphOutputs]);
	let rendered = 0;
	all.forEach((pair, i) => {
		const svg = tileSvg(pair.icon, pair.color);
		const hash = fingerprint(RENDERER, svg);
		if (record.isFresh(outputs[i], hash)) return;
		record.put(outputs[i], hash, new Resvg(svg).render().asPng());
		rendered++;
	});
	GLYPHS.forEach(({ icon, color }, i) => {
		const svg = glyphSvg(icon, color);
		const hash = fingerprint(RENDERER, svg);
		if (record.isFresh(glyphOutputs[i], hash)) return;
		record.put(glyphOutputs[i], hash, new Resvg(svg).render().asPng());
		rendered++;
	});
	return {
		rendered,
		removed,
		total: all.length + GLYPHS.length,
		kept: [...outputs, ...glyphOutputs]
	};
}

/** The source's MIME type, by extension. */
/** The catalog holds only SVG and PNG; generate-fixtures refuses WebP, which resvg can't decode. */
const MIME = { svg: 'image/svg+xml', png: 'image/png' };

/** What a `currentColor` logo draws in: the email body's text color, since email bodies are light. */
const TEXT_COLOR = '#1a1a1a';

/** A PNG's width over its height, from its header. */
function aspect(bytes, type) {
	if (type !== MIME.png || bytes.toString('ascii', 1, 4) !== 'PNG') {
		throw new Error(`Can't read the size of a ${type} file`);
	}
	return bytes.readUInt32BE(16) / bytes.readUInt32BE(20);
}

/**
 * The logo at `height` pixels: centered in a square, or at its own width. The source goes in as an
 * `<image>`, so SVG and PNG scale the same way. A `currentColor` SVG takes TEXT_COLOR.
 */
function logoPng({ source, height, square }, sourceBytes) {
	const ext = source.split('.').pop().toLowerCase();
	const mime = MIME[ext];
	if (!mime) throw new Error(`Unsupported logo format .${ext}`);
	let bytes = sourceBytes;
	let type = mime;
	if (ext === 'svg') {
		let svg = bytes.toString('utf8');
		if (svg.includes('currentColor')) {
			svg = svg.replace(/<svg\b/, `<svg color="${TEXT_COLOR}"`);
		}
		// Rasterized on its own first: resvg skips the images inside an SVG drawn as an `<image>`.
		bytes = new Resvg(svg, { fitTo: { mode: 'height', value: height * 4 } }).render().asPng();
		type = MIME.png;
	}
	const width = square ? height : Math.round(height * aspect(bytes, type));
	const wrapper = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">
<image width="${width}" height="${height}" preserveAspectRatio="xMidYMid meet" xlink:href="data:${type};base64,${bytes.toString('base64')}"/>
</svg>`;
	const image = new Resvg(wrapper).render();
	// resvg draws a source it can't decode as nothing rather than failing.
	if (!image.pixels.some((value, i) => i % 4 === 3 && value > 0)) {
		throw new Error('rendered blank');
	}
	return image.asPng();
}

/**
 * Renders every logo `email-logos.json` lists into backend/src/server/email/logos/, the folder
 * logos.rs embeds. A logo whose file is missing or won't render is skipped with a warning, and the
 * email shows its line without it, and is tried again on the next run.
 */
function renderLogos(record) {
	const entries = JSON.parse(readFileSync(join(DATA, 'email-logos.json'), 'utf8'));
	mkdirSync(LOGO_DIR, { recursive: true });
	const removed = prune(
		LOGO_DIR,
		entries.map((entry) => join(LOGO_DIR, entry.file))
	);
	let rendered = 0;
	const kept = [];
	for (const entry of entries) {
		const output = join(LOGO_DIR, entry.file);
		try {
			const source = readFileSync(join(UI, 'static', entry.source));
			const hash = fingerprint(
				RENDERER,
				entry.source,
				source,
				String(entry.height),
				String(entry.square)
			);
			if (!record.isFresh(output, hash)) {
				record.put(output, hash, logoPng(entry, source));
				rendered++;
			}
			kept.push(output);
		} catch (e) {
			rmSync(output, { force: true });
			console.warn(`  ⚠ No email logo ${entry.file} from ${entry.source}: ${e.message}`);
		}
	}
	return { rendered, removed, total: entries.length, kept };
}

const record = stepRecord('email-icons');
const tiles = renderTiles(record);
const logos = renderLogos(record);
record.retain([...tiles.kept, ...logos.kept]);
record.save();

if (tiles.rendered + tiles.removed + logos.rendered + logos.removed === 0) {
	console.log(
		`Email icon tiles (${tiles.total}) and logos (${logos.kept.length} of ${logos.total}) unchanged`
	);
} else {
	console.log(
		`Email icon tiles: ${tiles.rendered} of ${tiles.total} rendered, ${tiles.removed} removed`
	);
	console.log(
		`Email logos: ${logos.rendered} of ${logos.total} rendered, ${logos.removed} removed, ${logos.total - logos.kept.length} failed`
	);
}

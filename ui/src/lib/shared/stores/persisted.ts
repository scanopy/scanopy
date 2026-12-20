import { writable, type Writable } from 'svelte/store';
import { browser } from '$app/env';

/**
 * A store mirrored to localStorage under `key`, for per-viewer UI state such as which boxes or
 * sections the viewer collapsed, or the order they put inspector rows in.
 *
 * `parse` turns the stored JSON into a value, returning `fallback` for anything of the wrong
 * shape. `serialize` turns a value into something `JSON.stringify` writes. Storage can be
 * missing or throw (private windows, blocked site data), so every read and write is guarded and
 * the store falls back to `fallback`: losing the remembered state is acceptable, breaking the page
 * is not.
 */
export function persisted<T>(
	key: string,
	fallback: T,
	parse: (raw: unknown) => T,
	serialize: (value: T) => unknown = (value) => value
): Writable<T> {
	const store = writable<T>(load(key, fallback, parse));
	if (browser) {
		let initialized = false;
		store.subscribe((value) => {
			// The first call replays the loaded value; writing it back would be a no-op.
			if (initialized) save(key, serialize(value));
			initialized = true;
		});
	}
	return store;
}

/** A `Set<string>` store mirrored to localStorage under `key`. */
export function persistedSet(key: string): Writable<Set<string>> {
	return persisted<Set<string>>(
		key,
		new Set(),
		(raw) =>
			Array.isArray(raw)
				? new Set(raw.filter((v): v is string => typeof v === 'string'))
				: new Set(),
		(value) => [...value]
	);
}

/** Add `id` if absent, remove it if present. */
export function toggleInSet(store: Writable<Set<string>>, id: string): void {
	store.update((set) => {
		const next = new Set(set);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		return next;
	});
}

function load<T>(key: string, fallback: T, parse: (raw: unknown) => T): T {
	if (!browser) return fallback;
	try {
		const raw = localStorage.getItem(key);
		return raw === null ? fallback : parse(JSON.parse(raw));
	} catch {
		return fallback;
	}
}

function save(key: string, value: unknown): void {
	try {
		localStorage.setItem(key, JSON.stringify(value));
	} catch {
		// Storage unavailable; the state lives for this session only.
	}
}

import { describe, expect, it } from 'vitest';
import {
	createEmptyUserApiKeyFormData,
	type UserApiKey
} from '#lib/features/user_api_keys/queries.ts';
import { connectedKey, usedSince } from '#lib/shared/components/setup/setup-method.ts';

const now = Date.parse('2026-12-23T12:00:00Z');
const daysAgo = (days: number) => new Date(now - days * 24 * 60 * 60_000).toISOString();
const key = (changes: Partial<UserApiKey>): UserApiKey => ({
	...createEmptyUserApiKeyFormData(),
	key_type: 'mcp',
	permissions: 'Admin',
	site_ids: null,
	last_used: daysAgo(3),
	...changes
});
const connects = (changes: Partial<UserApiKey>, level: 'Admin' | 'Owner' = 'Admin') =>
	connectedKey([key(changes)], level, now) != null;

describe('whether an agent is connected already', () => {
	it('takes a key in recent use that can do the setup', () => {
		expect(connects({})).toBe(true);
		expect(connects({ permissions: 'Owner' })).toBe(true);
		expect(connects({ expires_at: daysAgo(-1) })).toBe(true);
	});

	it('leaves out a key without recent use', () => {
		expect(connects({ last_used: daysAgo(8) })).toBe(false);
		expect(connects({ last_used: null })).toBe(false);
	});

	it('leaves out a key the setup would be refused with', () => {
		expect(connects({ key_type: 'user' })).toBe(false);
		expect(connects({ is_enabled: false })).toBe(false);
		expect(connects({ expires_at: daysAgo(1) })).toBe(false);
		expect(connects({ site_ids: ['a'] })).toBe(false);
		expect(connects({ permissions: 'Viewer' })).toBe(false);
		expect(connects({}, 'Owner')).toBe(false);
	});
});

describe('usedSince', () => {
	it('counts only a use after the command appeared, not an older time from the cache', () => {
		const saved = { type: 'saved' as const, id: 'key', usedBefore: daysAgo(2) };
		expect(usedSince(saved, daysAgo(3))).toBe(false);
		expect(usedSince(saved, daysAgo(2))).toBe(false);
		expect(usedSince(saved, daysAgo(1))).toBe(true);
	});

	it('counts the first use of a new key', () => {
		const created = {
			type: 'new' as const,
			id: 'key',
			commands: { unix: '', windows: '', url: '', npm: { unix: 'nu', windows: 'nw' } }
		};
		expect(usedSince(created, null)).toBe(false);
		expect(usedSince(created, daysAgo(1))).toBe(true);
	});
});

import type { FormValue } from '#lib/shared/components/forms/validators.ts';
import type { ServerInstallSettings } from '#lib/features/billing/queries.ts';
import type { ServerHealth } from '#lib/features/servers/queries.ts';
import { webUrl } from '#lib/shared/utils/web-url.ts';
import {
	settings_serverSetup_databasePartInvalid,
	settings_serverSetup_retentionInvalid,
	settings_serverSetup_serverUrlInvalid,
	settings_serverSetup_smtpPasswordInvalid,
	settings_serverSetup_valueInvalid
} from '#lib/paraglide/messages.js';

/** Mirrors the backend's `LICENSE_KEY_PLACEHOLDER`, as `API_KEY_PLACEHOLDER` does for daemons. */
export const LICENSE_KEY_PLACEHOLDER = '<LICENSE_KEY>';
export const SMTP_PASSWORD_PLACEHOLDER = '<SMTP_PASSWORD>';
/** Mirrors the backend's `DATABASE_PASSWORD_PLACEHOLDER`, inside the database URL. */
export const DATABASE_PASSWORD_PLACEHOLDER = '<DATABASE_PASSWORD>';

/** `value` as it goes inside a single-quoted argument in bash, or in PowerShell on Windows. */
export function singleQuoted(value: string, windows: boolean): string {
	return windows ? value.replaceAll("'", "''") : value.replaceAll("'", "'\\''");
}

/**
 * Whether Windows PowerShell 5.1 passes `value` to a program unchanged in single quotes. It drops a
 * double quote, and a backslash that ends a value with a space takes in the arguments after it.
 */
export function fitsPowerShell(value: string): boolean {
	return !value.includes('"') && !/\s.*\\$/s.test(value);
}

// The command writes each value into an unquoted heredoc and then an env file, so it takes only
// the characters the backend accepts (`is_plain` in license/install_artifacts.rs). Checked here
// first so the field shows the problem, and for the SMTP password, which never reaches the
// backend.
const PLAIN = /^[A-Za-z0-9\-._~:/?#[\]@!&()*+,;=%]*$/;
export type Rule = (value: FormValue) => string | undefined;
export const plain: Rule = (value) =>
	PLAIN.test(String(value ?? '')) ? undefined : settings_serverSetup_valueInvalid();
// A database name or user sits in the URL as typed (`ExternalDatabase::validate`).
export const databasePart: Rule = (value) =>
	/^[A-Za-z0-9._-]*$/.test(String(value ?? '').trim())
		? undefined
		: settings_serverSetup_databasePartInvalid();
export const smtpPasswordRule: Rule = (value) =>
	PLAIN.test(String(value ?? '')) ? undefined : settings_serverSetup_smtpPasswordInvalid();
export const serverUrl: Rule = (value) => {
	const text = String(value ?? '').trim();
	if (!text) return undefined;
	return webUrl(text) && PLAIN.test(text) ? undefined : settings_serverSetup_serverUrlInvalid();
};
export const retentionDays: Rule = (value) => {
	if (value === '' || value == null) return undefined;
	const days = Number(value);
	return Number.isInteger(days) && days >= 0 ? undefined : settings_serverSetup_retentionInvalid();
};
/** A field's rules, checked on blur and submit while the feature it belongs to is chosen. */
export function rules(active: () => boolean, ...checks: Rule[]) {
	const check = ({ value }: { value: FormValue }) =>
		active() ? checks.map((c) => c(value)).find(Boolean) : undefined;
	return { onBlur: check, onSubmit: check };
}

/** The setup form's values before the user changes anything. */
export const DEFAULT_VALUES = {
	// Filled in on open: the server's own name, or the organization's next free default.
	server_name: '',
	// On unless the user unchecks it, so a first scan starts without installing a daemon.
	integrated_daemon: true,
	// On by default, since they ask for the same server address: a team server needs both.
	invites: true,
	daemon_poll: true,
	send_email: false,
	use_secure_session_cookies: false,
	disable_registration: false,
	admin_contact: false,
	retention: false,
	disable_update_check: false,
	disable_download_gateway: false,
	// Set and locked on when the key's production servers are all running.
	non_production: false,
	external_database: false,
	public_url: '',
	database_host: '',
	database_port: '',
	database_name: 'scanopy',
	database_username: 'scanopy',
	database_password: '',
	smtp_relay: '',
	smtp_port: '',
	smtp_username: '',
	smtp_email: '',
	smtp_password: '',
	server_admin_contact_email: '',
	snapshot_retention_days_override: ''
};

export type SetupFormValues = typeof DEFAULT_VALUES;

/**
 * The form values a saved setup was made from, for showing a server's command again. Passwords
 * never leave the browser, so they come back empty.
 */
export function formValuesFrom(saved: ServerInstallSettings): SetupFormValues {
	const db = saved.external_database ?? null;
	return {
		...DEFAULT_VALUES,
		integrated_daemon: saved.integrated_daemon ?? false,
		// A setup saved before these were recorded can't say, so it shows the form's defaults.
		invites: saved.invites ?? DEFAULT_VALUES.invites,
		daemon_poll: saved.daemon_poll ?? DEFAULT_VALUES.daemon_poll,
		send_email: saved.smtp_relay != null,
		use_secure_session_cookies: saved.use_secure_session_cookies ?? false,
		disable_registration: saved.disable_registration ?? false,
		admin_contact: saved.server_admin_contact_email != null,
		retention: saved.snapshot_retention_days_override != null,
		disable_update_check: saved.disable_update_check ?? false,
		disable_download_gateway: saved.disable_download_gateway ?? false,
		non_production: saved.non_production ?? false,
		external_database: db != null,
		public_url: saved.public_url ?? '',
		database_host: db?.host ?? '',
		database_port: db?.port != null ? String(db.port) : '',
		database_name: db?.name ?? DEFAULT_VALUES.database_name,
		database_username: db?.username ?? DEFAULT_VALUES.database_username,
		smtp_relay: saved.smtp_relay ?? '',
		smtp_port: saved.smtp_port != null ? String(saved.smtp_port) : '',
		smtp_username: saved.smtp_username ?? '',
		smtp_email: saved.smtp_email ?? '',
		server_admin_contact_email: saved.server_admin_contact_email ?? '',
		snapshot_retention_days_override:
			saved.snapshot_retention_days_override != null
				? String(saved.snapshot_retention_days_override)
				: ''
	};
}

/**
 * A new server's name: "{organization} server", numbered from 2 past the names the organization's
 * servers already have, so each server in the list reads differently.
 */
export function defaultServerName(base: string, taken: (string | null | undefined)[]): string {
	const names = new Set(taken.filter((name): name is string => !!name));
	if (!names.has(base)) return base;
	let n = 2;
	while (names.has(`${base} ${n}`)) n += 1;
	return `${base} ${n}`;
}

/**
 * Whether a server still awaits its install. A new setup of the same key type and class saves
 * over it rather than adding a server, so its name is free for the new setup to take.
 */
export function awaitsInstall(health: ServerHealth): boolean {
	switch (health) {
		case 'install_failed':
		case 'installing':
		case 'awaiting_connection':
		case 'unconfirmed':
			return true;
		case 'over_limit':
		case 'not_checking_in':
		case 'outdated':
		case 'confirmed':
		case 'healthy':
			return false;
	}
}

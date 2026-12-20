-- Licensed servers become the `servers` entity on Scanopy Cloud.
--
-- `license_instances` is renamed to `servers`. Every row and column carries over as it is: the
-- rename moves no data, and the existing rows are online-key servers that have checked in.
--
-- New columns:
-- - `key_type`: 'online' or 'offline'. Existing rows checked in, so they are online.
-- - `name`: a label the organization gives the server. NULL shows the default label.
-- - `confirmed_running`: an offline-key server never checks in, so a user marks it as running.
-- - `install_settings`: the settings saved in the setup form, which `scanopy server install`
--   fetches. They never hold a password.
-- - `install_report`: the latest coded install report.
--
-- `first_seen_at`, `last_seen_at` and `active_since` become nullable: a server created by the
-- setup form, or with an offline key, has not checked in.
--
-- Ships in a downtime release (`Deploy-Mode: downtime`): a container from before this release
-- reads `license_instances`, which no longer exists, and reads the timestamps as non-null.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

-- squawk-ignore renaming-table
ALTER TABLE license_instances RENAME TO servers;

ALTER INDEX IF EXISTS idx_license_instances_organization RENAME TO idx_servers_organization;

ALTER TABLE servers ADD COLUMN IF NOT EXISTS key_type TEXT NOT NULL DEFAULT 'online';
ALTER TABLE servers ADD COLUMN IF NOT EXISTS name TEXT;
ALTER TABLE servers ADD COLUMN IF NOT EXISTS confirmed_running BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE servers ADD COLUMN IF NOT EXISTS install_settings JSONB;
ALTER TABLE servers ADD COLUMN IF NOT EXISTS install_report JSONB;

-- The released container reads these with `row.get::<DateTime<Utc>>`, which panics on NULL. The
-- downtime release keeps it from running beside one that writes NULL.
-- squawk-ignore ban-drop-not-null
ALTER TABLE servers ALTER COLUMN first_seen_at DROP NOT NULL;
-- squawk-ignore ban-drop-not-null
ALTER TABLE servers ALTER COLUMN last_seen_at DROP NOT NULL;
-- squawk-ignore ban-drop-not-null
ALTER TABLE servers ALTER COLUMN active_since DROP NOT NULL;

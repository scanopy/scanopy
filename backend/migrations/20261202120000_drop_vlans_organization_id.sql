-- Drop vlans.organization_id. A VLAN takes its organization from its site, as subnets, hosts and
-- interfaces do, so the column only repeated `sites.organization_id`.
--
-- Not carried forward: the dropped value. On every row, live, closed (`valid_to IS NOT NULL`) and
-- snapshot (`snapshot_id IS NOT NULL`) alike, it is the organization of the row's site, which
-- `vlans.site_id` still names. Discarding it was approved on 2026-12-02. Dropping the column also
-- drops `vlans_organization_id_fkey`. Deleting an organization still deletes its VLANs, through
-- `vlans_site_id_fkey` and the site's own cascade.
--
-- Deploy-Mode: downtime. A v0.20.1 container selects the column and decodes it as a non-null
-- `Uuid`, so it fails on every VLAN read once the column is gone. Old and new containers never
-- run together in a downtime release, and rolling back means restoring the database. Each
-- `squawk-ignore` below relies on that window.

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- squawk-ignore require-concurrent-index-deletion
DROP INDEX IF EXISTS idx_vlans_organization;

-- squawk-ignore ban-drop-column
ALTER TABLE vlans DROP COLUMN organization_id;

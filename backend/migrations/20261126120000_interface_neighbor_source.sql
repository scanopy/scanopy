-- How each resolved adjacency is known (GH #863).
--
-- `interface_neighbor_interfaces` and `interface_neighbor_hosts` record which device is at the
-- other end of a port's link, but not how Scanopy knows it. The new `source` column records that,
-- as an `AttributeSource` in the same externally tagged JSON as `evidence_source` on
-- `interface_neighbor_candidates`: the integration whose LLDP/CDP evidence resolved it, the
-- forwarding table, or `Manual` for a link a person set. Resolution never deletes or overwrites a
-- `Manual` row.
--
-- Nothing is backfilled and nothing is dropped. Existing rows were all produced by resolution, and
-- none recorded which evidence produced them, so `Unspecified` states exactly that. A row takes its
-- real source the next time resolution writes it.
--
-- Additive and prod-safe: `ADD COLUMN` with a constant default is a catalog-only change on PG11+,
-- with no table rewrite. Snapshot and closed SCD2 rows take the default like live rows.

SET lock_timeout = '5s';
SET statement_timeout = '30s';

ALTER TABLE interface_neighbor_interfaces
    ADD COLUMN IF NOT EXISTS source JSONB NOT NULL DEFAULT '"Unspecified"'::jsonb;

ALTER TABLE interface_neighbor_hosts
    ADD COLUMN IF NOT EXISTS source JSONB NOT NULL DEFAULT '"Unspecified"'::jsonb;

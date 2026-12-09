-- Validate `tag_groups_root_tier_tag_id_fkey`, added `NOT VALID` in 20261209120000. A separate
-- step, so the add takes no long lock. The column is new, and its backfill names live tags only.

SET lock_timeout = '5s';
SET statement_timeout = '0';

ALTER TABLE tag_groups VALIDATE CONSTRAINT tag_groups_root_tier_tag_id_fkey;

-- no-transaction
--
-- Index `tag_groups.root_tier_tag_id`, so deleting a tag row finds the group it is the root tier
-- of (`ON DELETE SET NULL`) without scanning `tag_groups`. Outside a transaction because the index
-- is built `CONCURRENTLY`.

SET lock_timeout = '5s';
SET statement_timeout = '0';

CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_tag_groups_root_tier_tag_id
    ON tag_groups (root_tier_tag_id)
    WHERE root_tier_tag_id IS NOT NULL;

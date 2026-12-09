-- The Network Tier group's root tier: the tag whose row the spanning tree root bridge sits in,
-- and which automatic placement counts down from.
--
-- 1. `tag_groups.root_tier_tag_id`, set only on the Network Tier group. A foreign key, so a
--    reference that no longer resolves fails the write, and `ON DELETE SET NULL` clears it when the
--    tag row is deleted. A tag deleted through the API is closed, not deleted, and the server
--    moves the marker to the group's first remaining tag.
-- 2. Backfill: each organization's seeded Core tag becomes its root tier. Core is found as the
--    seeded (`source` System) live tag with the lowest position, not by name, because it may have
--    been renamed. A group whose seeded tags were all deleted gets its first live tag, which is the
--    row placement already counted from. An empty group keeps no marker.
-- 3. The seeded descriptions named a row ("Top row of the L2 map…", "Second row…"), which is
--    wrong once a tag moves. Each is rewritten by role where it still equals the seeded text, so a
--    description a person edited keeps their wording. The group's seeded description likewise.
--
-- Additive and prod-safe: a nullable `ADD COLUMN` is metadata-only, the foreign key is added
-- `NOT VALID` here and validated in the next migration, and the backfill touches one row per
-- organization. Older servers ignore the column and place hosts from row 0, as before.

SET lock_timeout = '5s';
SET statement_timeout = '30s';

ALTER TABLE tag_groups ADD COLUMN IF NOT EXISTS root_tier_tag_id UUID;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'tag_groups_root_tier_tag_id_fkey'
    ) THEN
        ALTER TABLE tag_groups
            ADD CONSTRAINT tag_groups_root_tier_tag_id_fkey
            FOREIGN KEY (root_tier_tag_id) REFERENCES tags (id) ON DELETE SET NULL
            NOT VALID;
    END IF;
END $$;

UPDATE tag_groups g
   SET root_tier_tag_id = (
       SELECT t.id
         FROM tags t
        WHERE t.tag_group_id = g.id
          AND t.valid_to IS NULL
          AND t.snapshot_id IS NULL
        ORDER BY (t.source->>'type' = 'System') DESC, t.position NULLS LAST, t.name, t.id
        LIMIT 1
   )
 WHERE g.group_type = 'NetworkTier'
   AND g.root_tier_tag_id IS NULL;

UPDATE tags t
   SET description = s.new_description
  FROM tag_groups g,
       (VALUES
           ('Top row of the L2 map: the switches the network converges on',
            'Switches the network converges on, where the spanning tree root usually sits'),
           ('Second row: switches that aggregate access switches',
            'Switches that aggregate access switches'),
           ('Third row: switches that endpoints plug into',
            'Switches that endpoints plug into')
       ) AS s(old_description, new_description)
 WHERE t.tag_group_id = g.id
   AND g.group_type = 'NetworkTier'
   AND t.valid_to IS NULL
   AND t.snapshot_id IS NULL
   AND t.description = s.old_description;

UPDATE tag_groups
   SET description = 'The tiers of the L2 map, top row first. A tag here puts a host in its tier''s row. Spanning tree and physical links place the rest, counting down from the root tier.'
 WHERE group_type = 'NetworkTier'
   AND description = 'Which row of the L2 map a host sits in, top row first. A tag here overrides the row spanning tree or link distance gives it.';

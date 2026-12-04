-- Network Tier tag group, and spanning tree state from SNMP.
--
-- 1. Every organization gets the Network Tier system group (`TagGroupType::NetworkTier`) with the
--    Core, Distribution and Access tags in that order, as `seed_data::STARTER_TAG_GROUPS` gives a
--    new one. A tag in this group puts a host in that row of the L2 map. A live tag that already
--    has one of these names keeps it, so the new tag is named apart from it, as the Visibility
--    group's Hidden tag was.
-- 2. Hosts gain a nullable spanning tree column, written by daemons that walk
--    BRIDGE-MIB dot1dStp. Nothing is dropped or moved, so nothing needs a backfill.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

INSERT INTO tag_groups (id, organization_id, name, description, group_type, entity_types, ordered)
SELECT gen_random_uuid(), o.id, 'Network Tier',
       'Which row of the L2 map a host sits in, top row first. A tag here overrides the row spanning tree or link distance gives it.',
       'NetworkTier', NULL, true
  FROM organizations o
 WHERE NOT EXISTS (
     SELECT 1 FROM tag_groups g
      WHERE g.organization_id = o.id AND g.group_type = 'NetworkTier'
 );

INSERT INTO tags (id, organization_id, name, description, color, icon, created_at, updated_at,
                  valid_from, tag_group_id, position, source)
SELECT gen_random_uuid(), g.organization_id,
       CASE WHEN EXISTS (
           SELECT 1 FROM tags t
            WHERE t.organization_id = g.organization_id AND t.name = s.name
              AND t.valid_to IS NULL AND t.snapshot_id IS NULL
       ) THEN s.name || ' (tier)' ELSE s.name END,
       s.description, s.color, s.icon, now(), now(), now(), g.id, s.position,
       '{"type": "System"}'::jsonb
  FROM tag_groups g
 CROSS JOIN (VALUES
     ('Core', 'Top row of the L2 map: the switches the network converges on', 'Purple', 'merge', 1),
     ('Distribution', 'Second row: switches that aggregate access switches', 'Indigo', 'split', 2),
     ('Access', 'Third row: switches that endpoints plug into', 'Sky', 'cable', 3)
 ) AS s(name, description, color, icon, position)
 WHERE g.group_type = 'NetworkTier'
   AND NOT EXISTS (
       SELECT 1 FROM tags t
        WHERE t.tag_group_id = g.id AND t.valid_to IS NULL AND t.snapshot_id IS NULL
   );

-- `spanning_tree` holds a `SpanningTree` as jsonb: the bridge address, and per tree the bridge's
-- priority, the root it sees, its root port and its port roles.
ALTER TABLE hosts ADD COLUMN IF NOT EXISTS spanning_tree JSONB;
ALTER TABLE hosts ADD COLUMN IF NOT EXISTS spanning_tree_source JSONB NOT NULL DEFAULT '"Unspecified"'::jsonb;

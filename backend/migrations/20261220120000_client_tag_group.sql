-- Client tag group.
--
-- Every organization gets the Client system group (`TagGroupType::Client`), as
-- `TagGroupType::system()` gives a new one. A tag in it names the client a site serves, so an MSP
-- can list its sites under each client. The group starts with no tags: clients are the
-- organization's own. Its scope (sites only) is computed, so `entity_types` is stored as NULL.
--
-- A custom group already named 'client', in any case, is renamed '<name> (custom)' and keeps its
-- tags and scope, as the tag groups migration did for 'application'. No custom group can take a
-- system group's name.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

UPDATE tag_groups
   SET name = name || ' (custom)', updated_at = now()
 WHERE group_type = 'Custom' AND lower(trim(name)) = 'client';

INSERT INTO tag_groups (id, organization_id, name, description, group_type, entity_types, ordered)
SELECT gen_random_uuid(), o.id, 'Client',
       'Tag a site with the client it serves, so the Sites tab can list sites under each client.',
       'Client', NULL, false
  FROM organizations o
 WHERE NOT EXISTS (
     SELECT 1 FROM tag_groups g
      WHERE g.organization_id = o.id AND g.group_type = 'Client'
 );

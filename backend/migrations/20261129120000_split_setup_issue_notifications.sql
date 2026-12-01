-- no-transaction
--
-- Splits the Setup sweep's bookkeeping in `organizations.notifications` into a Setup half and an
-- Issues half, after `SetupItem` lost its nine Issue types to the new `Issue` enum. Ships with
-- `Deploy-Mode: downtime`: the readers change in the same release, and no older server reads the
-- new shape. Every other `notifications` field (the plan-limit levels, the sunset, air-gap and
-- license ratchets) is left as it is, and so is `organizations.setup`, which holds step names only.
--
-- Old shape:
--   setup_items_open      [{"key": SetupItemKey, "open_since": ts}]
--   setup_items_reported  [SetupItemKey]
-- where SetupItemKey is {"type": "Org", "item_type"}, {"type": "Entity", "item_type",
-- "entity_id"}, {"type": "RunWarning", "daemon_id", "code"} or {"type": "FailedScans",
-- "daemon_id", "reason"}.
--
-- Where each value goes:
--
--   setup_items_open, Org key       -> setup_items_open [{"item_type", "open_since"}]. Only the
--                                      steps live here now; `item_type` and `open_since` carry over.
--   setup_items_open, other keys    -> issues_open [{"key": IssueKey, "open_since"}]. An Entity
--                                      key's `item_type` is renamed `issue_type`; RunWarning and
--                                      FailedScans keys carry over as they are. `open_since` carries
--                                      over.
--   setup_items_reported, Org key   -> setup_items_reported ["item_type"].
--   setup_items_reported, others    -> issues_reported [{"key": IssueKey, "priority",
--                                      "resolved_at"}]. `priority` is the key's priority now (see
--                                      below), the one the sweep holds it reported at. `resolved_at`
--                                      is null while the key is still open, and the migration time
--                                      otherwise, so that priority's re-email cooldown runs from now.
--   (new)                           -> issues_reported also gains every Issue open at migration
--                                      time that is already past its priority's email threshold and
--                                      not reported, at that priority, with `resolved_at` null. The
--                                      old daemon emails covered those Issues, so the first Issue
--                                      sweep doesn't email them again. Each key's priority and its
--                                      threshold (`IssuePriority::stuck_after`):
--                                        Broken (FailedScans)                       at once
--                                        Degraded (RunWarnings, SiteWithoutDaemon,
--                                          CredentialUnansweredOnDaemonHost)        open 24 h
--                                        Improvement (TargetlessCredential,
--                                          UncoveredIntegration, UnconfirmedHosts,
--                                          UnconfirmedSubnets)                      never
--                                      A DaemonHealth key's priority follows the daemon's status,
--                                      read from `daemons` in `DaemonHealth::of`'s order:
--                                        version at or below 0.11.9 (Unsupported)   Broken, at once
--                                        unreachable, or a DaemonPoll daemon silent
--                                          over 15 minutes                          Broken, at once
--                                        on standby, or never connected             Degraded, 24 h
--                                        otherwise (Outdated, Unknown)              Improvement, never
--                                      This release announces no daemon sunset
--                                      (`scheduled_sunsets()` is empty), so Unsupported is exactly
--                                      the 0.11.9 baseline and no daemon is Deprecated. A key whose
--                                      daemon is gone is Broken: it resolves on the first sweep.
--                                      A reported key holds the priority it was reported at, so an
--                                      Outdated daemon that later goes unreachable is emailed then.
--
-- Nothing is dropped. An Org key with an Issue type, or an Entity key with a step type, has no
-- place in the new shape (every Issue the old shape held names an entity, and every step is
-- org-wide), so the
-- migration raises an error before changing anything if it finds one.
--
-- Updates run in batches of 1000 rows with a COMMIT per batch (hence `-- no-transaction`),
-- keyset-paginated by `id`. Only an org still holding an old-shape entry is rewritten, so the
-- migration is idempotent: a second run changes nothing.

SET lock_timeout = '5s';
SET statement_timeout = '0';

DO $$
DECLARE
    issue_types TEXT[] := ARRAY[
        'DaemonHealth', 'UncoveredIntegration', 'TargetlessCredential',
        'CredentialUnansweredOnDaemonHost', 'SiteWithoutDaemon', 'RunWarnings', 'FailedScans',
        'UnconfirmedHosts', 'UnconfirmedSubnets'
    ];
    bad_count BIGINT;
BEGIN
    SELECT count(*)
      INTO bad_count
      FROM organizations o,
           LATERAL (
               SELECT e->'key' AS k
                 FROM jsonb_array_elements(
                          CASE WHEN jsonb_typeof(o.notifications->'setup_items_open') = 'array'
                               THEN o.notifications->'setup_items_open' ELSE '[]'::jsonb END) e
                WHERE e ? 'key'
               UNION ALL
               SELECT e AS k
                 FROM jsonb_array_elements(
                          CASE WHEN jsonb_typeof(o.notifications->'setup_items_reported') = 'array'
                               THEN o.notifications->'setup_items_reported' ELSE '[]'::jsonb END) e
                WHERE jsonb_typeof(e) = 'object'
           ) keys
     WHERE (keys.k->>'type' = 'Org' AND keys.k->>'item_type' = ANY(issue_types))
        OR (keys.k->>'type' = 'Entity' AND NOT keys.k->>'item_type' = ANY(issue_types));

    IF bad_count > 0 THEN
        RAISE EXCEPTION
            'organizations.notifications holds % Setup sweep key(s) with no place in the split: an Org key with an Issue type, or an Entity key with a step type',
            bad_count;
    END IF;
END $$;

DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
    now_text TEXT := to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"');
BEGIN
    LOOP
        SELECT array_agg(id ORDER BY id)
          INTO batch
          FROM (SELECT id FROM organizations
                 WHERE id > last_id
                 ORDER BY id LIMIT 1000) o;

        EXIT WHEN batch IS NULL;

        WITH src AS (
            SELECT o.id,
                   CASE WHEN jsonb_typeof(o.notifications->'setup_items_open') = 'array'
                        THEN o.notifications->'setup_items_open' ELSE '[]'::jsonb END AS open_list,
                   CASE WHEN jsonb_typeof(o.notifications->'setup_items_reported') = 'array'
                        THEN o.notifications->'setup_items_reported' ELSE '[]'::jsonb END AS reported_list,
                   CASE WHEN jsonb_typeof(o.notifications->'issues_open') = 'array'
                        THEN o.notifications->'issues_open' ELSE '[]'::jsonb END AS issues_open,
                   CASE WHEN jsonb_typeof(o.notifications->'issues_reported') = 'array'
                        THEN o.notifications->'issues_reported' ELSE '[]'::jsonb END AS issues_reported
              FROM organizations o
             WHERE o.id = ANY(batch)
        ),
        old_shape AS (
            -- Orgs holding an entry not yet split: an open entry with a `key`, or a reported key
            -- object.
            SELECT s.*
              FROM src s
             WHERE EXISTS (SELECT 1 FROM jsonb_array_elements(s.open_list) e WHERE e ? 'key')
                OR EXISTS (SELECT 1 FROM jsonb_array_elements(s.reported_list) e
                            WHERE jsonb_typeof(e) = 'object')
        ),
        -- Every old-shape open Issue entry, with its new key and its issue type.
        moved_open AS (
            SELECT s.id,
                   e.ord,
                   e.value->'key' AS old_key,
                   e.value->'open_since' AS open_since,
                   CASE WHEN e.value->'key'->>'type' = 'Entity'
                        THEN jsonb_build_object(
                                 'type', 'Entity',
                                 'issue_type', e.value->'key'->'item_type',
                                 'entity_id', e.value->'key'->'entity_id')
                        ELSE e.value->'key' END AS new_key,
                   CASE e.value->'key'->>'type'
                        WHEN 'Entity' THEN e.value->'key'->>'item_type'
                        WHEN 'RunWarning' THEN 'RunWarnings'
                        WHEN 'FailedScans' THEN 'FailedScans' END AS issue_type
              FROM old_shape s,
                   jsonb_array_elements(s.open_list) WITH ORDINALITY e(value, ord)
             WHERE e.value ? 'key' AND e.value->'key'->>'type' <> 'Org'
        ),
        -- Every old-shape reported Issue key, with its new key and whether it is still open.
        moved_reported AS (
            SELECT s.id,
                   e.ord,
                   CASE WHEN e.value->>'type' = 'Entity'
                        THEN jsonb_build_object(
                                 'type', 'Entity',
                                 'issue_type', e.value->'item_type',
                                 'entity_id', e.value->'entity_id')
                        ELSE e.value END AS new_key,
                   CASE e.value->>'type'
                        WHEN 'Entity' THEN e.value->>'item_type'
                        WHEN 'RunWarning' THEN 'RunWarnings'
                        WHEN 'FailedScans' THEN 'FailedScans' END AS issue_type,
                   s.open_list @> jsonb_build_array(jsonb_build_object('key', e.value)) AS still_open
              FROM old_shape s,
                   jsonb_array_elements(s.reported_list) WITH ORDINALITY e(value, ord)
             WHERE jsonb_typeof(e.value) = 'object' AND e.value->>'type' <> 'Org'
        ),
        -- Each moved key's priority now: its type's, or for a DaemonHealth key its daemon's
        -- status's, in `DaemonHealth::of`'s order.
        key_priority AS (
            SELECT k.id,
                   k.new_key,
                   CASE
                       WHEN k.issue_type = 'FailedScans' THEN 'Broken'
                       WHEN k.issue_type IN ('RunWarnings', 'SiteWithoutDaemon',
                                             'CredentialUnansweredOnDaemonHost') THEN 'Degraded'
                       WHEN k.issue_type = 'DaemonHealth' THEN
                           CASE
                               WHEN d.id IS NULL THEN 'Broken'
                               WHEN substring(d.version from '^(\d+\.\d+\.\d+)') IS NOT NULL
                                    AND string_to_array(
                                            substring(d.version from '^(\d+\.\d+\.\d+)'), '.'
                                        )::int[] <= ARRAY[0, 11, 9] THEN 'Broken'
                               WHEN d.is_unreachable THEN 'Broken'
                               WHEN lower(trim(both '"' from d.mode)) IN ('daemon_poll', 'pull')
                                    AND d.last_seen < now() - interval '15 minutes' THEN 'Broken'
                               WHEN d.standby OR d.last_seen IS NULL THEN 'Degraded'
                               ELSE 'Improvement'
                           END
                       ELSE 'Improvement'
                   END AS priority
              FROM (SELECT id, new_key, issue_type FROM moved_open
                    UNION
                    SELECT id, new_key, issue_type FROM moved_reported) k
              LEFT JOIN daemons d
                     ON k.issue_type = 'DaemonHealth'
                    AND d.id = (k.new_key->>'entity_id')::uuid
        ),
        -- Open Issues not reported before and already past their priority's threshold.
        past_threshold AS (
            SELECT m.id, m.ord, m.new_key, p.priority
              FROM moved_open m
              JOIN old_shape s ON s.id = m.id
              JOIN key_priority p ON p.id = m.id AND p.new_key = m.new_key
             WHERE NOT s.reported_list @> jsonb_build_array(m.old_key)
               AND CASE p.priority
                       WHEN 'Broken' THEN TRUE
                       WHEN 'Degraded'
                           THEN (m.open_since #>> '{}')::timestamptz <= now() - interval '24 hours'
                       ELSE FALSE
                   END
        ),
        split AS (
            SELECT s.id,
                   -- Steps: old-shape Org entries reshaped, entries already split kept.
                   COALESCE((
                       SELECT jsonb_agg(
                                  CASE WHEN e.value ? 'key'
                                       THEN jsonb_build_object(
                                                'item_type', e.value->'key'->'item_type',
                                                'open_since', e.value->'open_since')
                                       ELSE e.value END
                                  ORDER BY e.ord)
                         FROM jsonb_array_elements(s.open_list) WITH ORDINALITY e(value, ord)
                        WHERE NOT e.value ? 'key' OR e.value->'key'->>'type' = 'Org'
                   ), '[]'::jsonb) AS setup_items_open,
                   COALESCE((
                       SELECT jsonb_agg(
                                  CASE WHEN jsonb_typeof(e.value) = 'object'
                                       THEN e.value->'item_type' ELSE e.value END
                                  ORDER BY e.ord)
                         FROM jsonb_array_elements(s.reported_list) WITH ORDINALITY e(value, ord)
                        WHERE jsonb_typeof(e.value) <> 'object' OR e.value->>'type' = 'Org'
                   ), '[]'::jsonb) AS setup_items_reported,
                   s.issues_open || COALESCE((
                       SELECT jsonb_agg(
                                  jsonb_build_object('key', m.new_key, 'open_since', m.open_since)
                                  ORDER BY m.ord)
                         FROM moved_open m
                        WHERE m.id = s.id
                   ), '[]'::jsonb) AS issues_open,
                   s.issues_reported || COALESCE((
                       SELECT jsonb_agg(
                                  jsonb_build_object(
                                      'key', r.new_key,
                                      'priority', p.priority,
                                      'resolved_at', CASE WHEN r.still_open THEN 'null'::jsonb
                                                          ELSE to_jsonb(now_text) END)
                                  ORDER BY r.ord)
                         FROM moved_reported r
                         JOIN key_priority p ON p.id = r.id AND p.new_key = r.new_key
                        WHERE r.id = s.id
                   ), '[]'::jsonb) || COALESCE((
                       SELECT jsonb_agg(
                                  jsonb_build_object(
                                      'key', p.new_key,
                                      'priority', p.priority,
                                      'resolved_at', 'null'::jsonb)
                                  ORDER BY p.ord)
                         FROM past_threshold p
                        WHERE p.id = s.id
                   ), '[]'::jsonb) AS issues_reported
              FROM old_shape s
        )
        UPDATE organizations o
           SET notifications = o.notifications
                   || jsonb_build_object(
                          'setup_items_open', split.setup_items_open,
                          'setup_items_reported', split.setup_items_reported,
                          'issues_open', split.issues_open,
                          'issues_reported', split.issues_reported)
          FROM split
         WHERE o.id = split.id;

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

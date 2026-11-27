-- no-transaction
--
-- A container's Compose project moves from `details.compose_project` to
-- `details.orchestration = {"type": "Compose", "project": <project>}` in the
-- `virtualization_metadata` of Docker and Podman container services (`services`) and container
-- hosts (`hosts`). `orchestration` also carries the Compose service and replica number, or a Swarm
-- task's service and slot, which daemons from v0.20.2 report and older rows never held.
--
-- Carried forward on every row, live, closed (`valid_to IS NOT NULL`) and snapshot
-- (`snapshot_id IS NOT NULL`), in place: `valid_from`, `valid_to`, `lineage_id` and `snapshot_id`
-- are untouched. Nothing is dropped. Rows without a `compose_project` string are left alone.
--
-- Batched at 1000 rows per COMMIT (hence `-- no-transaction`), keyset-paginated by `id`.
-- Re-running is harmless: a rewritten row no longer holds `compose_project`.
SET lock_timeout = '5s';
SET statement_timeout = '0';

DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
BEGIN
    LOOP
        SELECT array_agg(id ORDER BY id)
          INTO batch
          FROM (SELECT id FROM services
                 WHERE id > last_id
                   AND virtualization_metadata ->> 'type' IN ('Docker', 'Podman')
                   AND jsonb_typeof(virtualization_metadata #> '{details,compose_project}') = 'string'
                 ORDER BY id LIMIT 1000) t;

        EXIT WHEN batch IS NULL;

        UPDATE services
           SET virtualization_metadata = jsonb_set(
                   virtualization_metadata #- '{details,compose_project}',
                   '{details,orchestration}',
                   jsonb_build_object(
                       'type', 'Compose',
                       'project', virtualization_metadata #> '{details,compose_project}'
                   )
               )
         WHERE id = ANY(batch);

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
BEGIN
    LOOP
        SELECT array_agg(id ORDER BY id)
          INTO batch
          FROM (SELECT id FROM hosts
                 WHERE id > last_id
                   AND virtualization_metadata ->> 'type' IN ('Docker', 'Podman')
                   AND jsonb_typeof(virtualization_metadata #> '{details,compose_project}') = 'string'
                 ORDER BY id LIMIT 1000) t;

        EXIT WHEN batch IS NULL;

        UPDATE hosts
           SET virtualization_metadata = jsonb_set(
                   virtualization_metadata #- '{details,compose_project}',
                   '{details,orchestration}',
                   jsonb_build_object(
                       'type', 'Compose',
                       'project', virtualization_metadata #> '{details,compose_project}'
                   )
               )
         WHERE id = ANY(batch);

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

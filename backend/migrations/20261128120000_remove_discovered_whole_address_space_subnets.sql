-- no-transaction
--
-- Remove the `0.0.0.0/0` subnets discovery created from a Windows adapter's bogus prefix.
--
-- A Windows adapter can report `0.0.0.0`, a `/0` prefix, or its subnet's broadcast address among
-- its own addresses. A daemon older than v0.20.0 turned these into a `0.0.0.0/0` subnet with a
-- Discovery source, listed it among the daemon's interfaced subnets, and every scan swept it.
-- Daemons now drop those addresses, and the server refuses a discovered `0.0.0.0/0`. This
-- migration clears the rows already stored.
--
-- Matched subnets: `cidr = '0.0.0.0/0'` with a discovery source (Discovery, DiscoveryWithMatch,
-- Inferred), live, closed (`valid_to IS NOT NULL`) and snapshot (`snapshot_id IS NOT NULL`)
-- alike. The seeded Internet and Remote rows carry `source = System` and are not matched.
--
-- Where each value goes:
--
-- 1. An `ip_addresses` row on a matched subnet whose address is `0.0.0.0`, `255.255.255.255`, or
--    the broadcast address of the subnet it would move to is deleted. None of these is an address
--    the host can be reached at. Service bindings that name the row cascade with it.
-- 2. Any other `ip_addresses` row moves to the longest-prefix subnet on the same site that
--    contains its address, excluding any `/0`. A live or closed row (`snapshot_id IS NULL`) moves
--    to a live subnet. A snapshot row moves to a subnet of the same snapshot. A row with
--    `valid_to IS NULL` whose `(host_id, target subnet, ip_address)` key is already held by
--    another such row is deleted instead: the address is already recorded there
--    (`idx_ip_addresses_unique_live`).
-- 3. A row that no other subnet contains stays where it is, on its `0.0.0.0/0`.
-- 4. A matched subnet left holding no address is deleted. The delete cascades its
--    `daemon_interfaced_subnets`, `discovery_subnets` and `subnet_vlans` rows, and sets
--    `discovery_warnings.subnet_id` to NULL; the warning keeps its CIDR in `details`.
-- 5. A matched subnet still holding an address (step 3) is kept, but its
--    `daemon_interfaced_subnets` and `discovery_subnets` rows are deleted, so no scan sweeps it.
--
-- Batched at about 1000 rows with a COMMIT per batch (hence `-- no-transaction`). Each step skips
-- what an earlier run already did, so re-running from any partial state finishes the job.

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- Steps 1-3: the addresses on matched subnets.
DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
    rec RECORD;
    target_id UUID;
    target_cidr INET;
BEGIN
    PERFORM set_config('lock_timeout', '5s', false);
    PERFORM set_config('statement_timeout', '0', false);

    LOOP
        SELECT array_agg(id ORDER BY id)
        INTO batch
        FROM (
            SELECT ia.id
            FROM ip_addresses ia
            JOIN subnets s ON s.id = ia.subnet_id
            WHERE ia.id > last_id
              AND s.cidr::jsonb #>> '{}' = '0.0.0.0/0'
              AND s.source->>'type' IN ('Discovery', 'DiscoveryWithMatch', 'Inferred')
            ORDER BY ia.id
            LIMIT 1000
        ) next_rows;

        EXIT WHEN batch IS NULL;

        FOR rec IN
            SELECT ia.id, ia.host_id, ia.ip_address, ia.valid_to, ia.snapshot_id, s.site_id
            FROM ip_addresses ia
            JOIN subnets s ON s.id = ia.subnet_id
            WHERE ia.id = ANY(batch)
            ORDER BY ia.id
        LOOP
            IF host(rec.ip_address) IN ('0.0.0.0', '255.255.255.255') THEN
                DELETE FROM ip_addresses WHERE id = rec.id;
                CONTINUE;
            END IF;

            SELECT t.id, (t.cidr::jsonb #>> '{}')::inet
            INTO target_id, target_cidr
            FROM subnets t
            WHERE t.site_id = rec.site_id
              AND masklen((t.cidr::jsonb #>> '{}')::inet) > 0
              AND (t.cidr::jsonb #>> '{}')::inet >>= rec.ip_address
              AND (
                  (rec.snapshot_id IS NULL AND t.valid_to IS NULL AND t.snapshot_id IS NULL)
                  OR (rec.snapshot_id IS NOT NULL AND t.snapshot_id = rec.snapshot_id)
              )
            ORDER BY masklen((t.cidr::jsonb #>> '{}')::inet) DESC
            LIMIT 1;

            IF target_id IS NULL THEN
                CONTINUE;
            END IF;

            IF family(target_cidr) = 4
               AND masklen(target_cidr) <= 30
               AND host(rec.ip_address) = host(broadcast(target_cidr)) THEN
                DELETE FROM ip_addresses WHERE id = rec.id;
            ELSIF rec.valid_to IS NULL AND EXISTS (
                SELECT 1 FROM ip_addresses other
                WHERE other.host_id = rec.host_id
                  AND other.subnet_id = target_id
                  AND other.ip_address = rec.ip_address
                  AND other.valid_to IS NULL
            ) THEN
                DELETE FROM ip_addresses WHERE id = rec.id;
            ELSE
                UPDATE ip_addresses SET subnet_id = target_id WHERE id = rec.id;
            END IF;
        END LOOP;

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

-- Step 5: a matched subnet that still holds an address leaves every scan.
DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
BEGIN
    PERFORM set_config('lock_timeout', '5s', false);
    PERFORM set_config('statement_timeout', '0', false);

    LOOP
        SELECT array_agg(id ORDER BY id)
        INTO batch
        FROM (
            SELECT s.id
            FROM subnets s
            WHERE s.id > last_id
              AND s.cidr::jsonb #>> '{}' = '0.0.0.0/0'
              AND s.source->>'type' IN ('Discovery', 'DiscoveryWithMatch', 'Inferred')
            ORDER BY s.id
            LIMIT 1000
        ) next_rows;

        EXIT WHEN batch IS NULL;

        DELETE FROM daemon_interfaced_subnets WHERE subnet_id = ANY(batch);
        DELETE FROM discovery_subnets WHERE subnet_id = ANY(batch);

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

-- Step 4: a matched subnet left holding nothing is deleted.
DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
BEGIN
    PERFORM set_config('lock_timeout', '5s', false);
    PERFORM set_config('statement_timeout', '0', false);

    LOOP
        SELECT array_agg(id ORDER BY id)
        INTO batch
        FROM (
            SELECT s.id
            FROM subnets s
            WHERE s.id > last_id
              AND s.cidr::jsonb #>> '{}' = '0.0.0.0/0'
              AND s.source->>'type' IN ('Discovery', 'DiscoveryWithMatch', 'Inferred')
            ORDER BY s.id
            LIMIT 1000
        ) next_rows;

        EXIT WHEN batch IS NULL;

        DELETE FROM subnets s
        WHERE s.id = ANY(batch)
          AND NOT EXISTS (SELECT 1 FROM ip_addresses ia WHERE ia.subnet_id = s.id);

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

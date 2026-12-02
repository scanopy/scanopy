-- no-transaction
--
-- Splits the weekly Issue summary off the `issue_alerts` email setting into its own
-- `issue_digest` setting in `users.email_settings`.
--
-- Where each value goes:
--   users.email_settings.issue_alerts  stays, and its value is copied into
--   users.email_settings.issue_digest  (new), so a user who switched the alerts off, which until
--                                      now also stopped the weekly summary, still gets neither.
-- A user with no `issue_alerts` key gets no `issue_digest` key either: both read as on by default.
-- A user who already holds `issue_digest` keeps it. Nothing is dropped.
--
-- Additive: an older server ignores the new key. Updates run in batches of 1000 rows with a
-- COMMIT per batch (hence `-- no-transaction`).

SET lock_timeout = '5s';

DO $$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch UUID[];
BEGIN
    LOOP
        SELECT array_agg(id ORDER BY id)
          INTO batch
          FROM (SELECT id FROM users
                 WHERE id > last_id
                   AND email_settings ? 'issue_alerts'
                   AND NOT email_settings ? 'issue_digest'
                 ORDER BY id LIMIT 1000) u;

        EXIT WHEN batch IS NULL;

        UPDATE users
           SET email_settings = email_settings
                   || jsonb_build_object('issue_digest', email_settings->'issue_alerts')
         WHERE id = ANY(batch);

        last_id := batch[array_length(batch, 1)];
        COMMIT;
    END LOOP;
END $$;

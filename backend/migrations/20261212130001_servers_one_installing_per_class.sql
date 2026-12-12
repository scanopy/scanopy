-- no-transaction
-- One installing server per organization and class. Saving the setup form again for the same
-- class reuses the installing row, so a server still installing never appears twice. A row is
-- installing until its first check-in sets `first_seen_at`.

SET lock_timeout = '5s';
SET statement_timeout = '120s';

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS idx_servers_one_installing_per_class
    ON servers (organization_id, non_production)
    WHERE first_seen_at IS NULL AND key_type = 'online';

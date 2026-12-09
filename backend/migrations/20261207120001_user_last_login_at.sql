-- Last sign-in per user, for deleting inactive organizations on Cloud.
--
-- `users.last_login_at` is set on every sign-in: password login, registration, OIDC, email
-- verification and password reset. On Scanopy Cloud, an organization on the Free plan or a
-- lapsed license whose users have none of them signed in for 24 months is emailed notice and
-- then deleted.
--
-- Existing users start at the migration time, so the 24 months count from this release and
-- nothing is inferred from older data. `now()` is stable, so Postgres stores it once as the
-- column's default and fills existing rows from it without rewriting the table: no backfill
-- `UPDATE` runs.
--
-- Expand only: one column added with a default, nothing dropped or rewritten.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE users ADD COLUMN IF NOT EXISTS last_login_at TIMESTAMPTZ NOT NULL DEFAULT now();

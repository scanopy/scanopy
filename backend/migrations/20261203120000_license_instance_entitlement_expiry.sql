-- When the entitlement Scanopy Cloud handed a server at its latest check-in runs out: its paid-
-- through date at that check-in plus the buffer and grace days. A server that stops checking in
-- keeps that entitlement and turns read-only on this date, which the "Reconnect the server" Issue
-- names. Expand only: rows written before this migration hold NULL until their next check-in, and
-- the Issue falls back to the organization's paid-through date for them.
SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE license_instances ADD COLUMN entitlement_expires_at TIMESTAMPTZ;

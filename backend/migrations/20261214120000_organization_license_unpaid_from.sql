-- Start of the earliest license period an open send-invoice invoice bills
-- for, held on the org row.
--
-- While such an invoice is open, `license_paid_through` carries its
-- provisional date (due + 30), but an air-gapped key minted then only covers
-- up to this date. Holding it on the row lets the air-gapped expiry warning
-- and the plan-change lock read the same date the key carries, without a
-- Stripe call on every org read. Set when the invoice is issued, cleared when
-- it is paid or voided.
--
-- Expand-only: a nullable column is a metadata-only change in PG11+.
SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE organizations
    ADD COLUMN license_unpaid_from timestamptz;

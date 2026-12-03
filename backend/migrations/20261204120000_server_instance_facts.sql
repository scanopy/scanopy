-- What a self-hosted server records about itself for the Server Issues, on its one
-- `server_instance` row, so every container reads the same facts and the hourly Issue sweep reads
-- them with no request in hand.
--
-- `last_request_origin` is the origin of the latest browser request, and `last_request_origin_at`
-- when it was recorded. `forwarded_header_seen_at` is when a request last named its client in a
-- forwarding header while SCANOPY_CLIENT_IP_SOURCE was unset. `email_last_error` is the error the
-- latest email send failed with, NULL once a send succeeds, and `email_last_error_at` when that
-- outcome was recorded.
--
-- Expand only: nullable columns, nothing dropped or rewritten. Scanopy Cloud has no row.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE server_instance
    ADD COLUMN IF NOT EXISTS last_request_origin TEXT,
    ADD COLUMN IF NOT EXISTS last_request_origin_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS forwarded_header_seen_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS email_last_error TEXT,
    ADD COLUMN IF NOT EXISTS email_last_error_at TIMESTAMPTZ;

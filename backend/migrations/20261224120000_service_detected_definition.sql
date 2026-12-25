-- The type scans detect for a service whose type a person chose (GH #934).
--
-- `service_definition` holds the type every reader shows. `detected_definition` holds what scans
-- last reported, and is set only while a person's choice is in effect. NULL means the type comes
-- from scans, which is true of every row today: earlier corrections left no trace to backfill.
--
-- An old server never reads or writes the column.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE services ADD COLUMN detected_definition TEXT;

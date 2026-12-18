-- The latest stage a daemon's install reported, and how it went.
--
-- `scanopy daemon install` posts a report after each install step to the daemon's own server,
-- and the server records refusals of a provisioned daemon's first connection here too. The setup
-- wizard shows the stages from it. The JSON holds a stage, a coded outcome and a time: no error
-- text, addresses, paths or keys.
--
-- NULL for every existing daemon and for daemons installed by earlier commands, which report
-- nothing. Expand only: one nullable column added, nothing dropped or rewritten.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE daemons ADD COLUMN IF NOT EXISTS install_report JSONB;

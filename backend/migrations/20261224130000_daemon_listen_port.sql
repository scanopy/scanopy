-- The port a ServerPoll daemon listens on when a reverse proxy answers at its address. NULL when
-- the daemon itself answers there.
--
-- Until now a daemon served only HTTP, so every https:// address is a proxy's. Those rows get the
-- port their install command already uses: the one in the address, or 443. LEAST keeps a row whose
-- address has an impossible port readable. The mode has two older names, which rows still hold.
SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- squawk-ignore prefer-bigint-over-int
ALTER TABLE daemons ADD COLUMN listen_port integer;

UPDATE daemons
SET listen_port = LEAST(COALESCE(
    substring(lower(url) FROM '^https://[^/?#]*:([0-9]{1,5})(?:[/?#]|$)')::integer,
    443
), 65535)
WHERE mode IN ('"server_poll"', '"push"', '"Push"')
  AND lower(url) LIKE 'https://%';

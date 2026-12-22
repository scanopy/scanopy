-- API key type.
--
-- `user_api_keys` holds two types of key: 'User' for the REST API and 'Mcp' for the MCP server.
-- Both act as a person, with a role and sites. Every key that exists today is a user key, which is
-- the default. A constant default is stored in the catalog, so the table isn't rewritten.
--
-- An old server never reads the column. It refuses a new MCP key by its `scp_m_` prefix.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

ALTER TABLE user_api_keys ADD COLUMN key_type TEXT NOT NULL DEFAULT 'User';

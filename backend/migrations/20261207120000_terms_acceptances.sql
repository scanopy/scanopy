-- Terms acceptance records: one row per Terms of Service acceptance on Scanopy Cloud, with the
-- version accepted (the effective date of the terms in force), the time, the user and their
-- email, the organization and its name, the client IP address and the method. The server writes
-- a row in the transaction that sets `users.terms_accepted_at`.
--
-- A record outlives its user and organization as evidence of the agreement. Deleting either
-- clears the id (ON DELETE SET NULL) and keeps the copied email and organization name. The
-- server's daily retention sweep stamps `user_deleted_at` on a row whose `user_id` it finds
-- cleared, and deletes the row 6 years later. Nothing else updates or deletes a row.
--
-- Expand only: a new table, nothing dropped or rewritten. No backfill: earlier acceptances have
-- no version, IP address or method to recover, so `users.terms_accepted_at` stays their only
-- evidence.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

CREATE TABLE IF NOT EXISTS terms_acceptances (
    id UUID PRIMARY KEY,
    created_at TIMESTAMPTZ NOT NULL,
    user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    organization_id UUID REFERENCES organizations(id) ON DELETE SET NULL,
    email TEXT NOT NULL,
    organization_name TEXT NOT NULL,
    terms_version DATE NOT NULL,
    ip_address INET NOT NULL,
    method TEXT NOT NULL CHECK (
        method IN (
            'PasswordSignUp',
            'PasswordInviteSignUp',
            'OidcSignUp',
            'OidcInviteSignUp',
            'Reacceptance'
        )
    ),
    oidc_provider TEXT,
    user_deleted_at TIMESTAMPTZ,
    CONSTRAINT terms_acceptances_oidc_provider CHECK (
        (method IN ('OidcSignUp', 'OidcInviteSignUp')) = (oidc_provider IS NOT NULL)
    )
);

-- The table is new and empty, so a plain build holds its lock for no time.
-- squawk-ignore require-concurrent-index-creation
CREATE INDEX IF NOT EXISTS idx_terms_acceptances_user_id ON terms_acceptances (user_id);

-- squawk-ignore require-concurrent-index-creation
CREATE INDEX IF NOT EXISTS idx_terms_acceptances_organization_id
    ON terms_acceptances (organization_id);

-- squawk-ignore require-concurrent-index-creation
CREATE INDEX IF NOT EXISTS idx_terms_acceptances_user_deleted_at
    ON terms_acceptances (user_deleted_at);

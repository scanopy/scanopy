-- Terms acceptance records: one row per Terms of Service acceptance on Scanopy Cloud, with the
-- version accepted (the effective date of the terms in force), the time, the user, the
-- organization they were in, the client IP address and the method. The server writes a row in
-- the transaction that sets `users.terms_accepted_at`, and never updates or deletes one; a row
-- goes when its user or organization is deleted.
--
-- Expand only: a new table, nothing dropped or rewritten. No backfill: earlier acceptances have
-- no version, IP address or method to recover, so `users.terms_accepted_at` stays their only
-- evidence.

SET lock_timeout = '5s';
SET statement_timeout = '5s';

CREATE TABLE IF NOT EXISTS terms_acceptances (
    id UUID PRIMARY KEY,
    created_at TIMESTAMPTZ NOT NULL,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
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

-- One-time links that prove a person can read an email address.
--
-- A link is emailed to `email` and, opened by `user_id` while signed in,
-- marks that address verified on the account. The address is copied here
-- rather than looked up later, so a link stops working once the address on
-- the account changes. Like every other secret, only SHA-256(token) is stored.
CREATE TABLE email_verification_tokens (
    id         UUID PRIMARY KEY,
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Lower-cased, like users.email.
    email      TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    -- Set when the link is used, or when another link verified the same
    -- address first.
    used_at    TIMESTAMPTZ
);

-- The rate limits count the links sent recently to an address and by an
-- account.
CREATE INDEX email_verification_tokens_email_idx
    ON email_verification_tokens (email, created_at);
CREATE INDEX email_verification_tokens_user_id_idx
    ON email_verification_tokens (user_id, created_at);

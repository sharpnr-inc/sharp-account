-- A second email address on the account, set on the profile page.
--
-- It is private to the account: never shared with apps (UserInfo only has
-- `email`) and never used to sign in. Like the primary address it starts
-- unverified, and a link sent to it verifies it.
--
-- Deliberately not UNIQUE across accounts: refusing an address because
-- another account already uses it would tell whoever typed it that the
-- address has a Sharpnr account.
ALTER TABLE users
    ADD COLUMN secondary_email          TEXT,
    ADD COLUMN secondary_email_verified BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT users_secondary_email_differs CHECK (secondary_email <> email);

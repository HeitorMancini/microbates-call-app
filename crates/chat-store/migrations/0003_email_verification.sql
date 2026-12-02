ALTER TABLE users ADD COLUMN email_verification_required boolean NOT NULL DEFAULT false;
ALTER TABLE users ALTER COLUMN email_verification_required SET DEFAULT true;

CREATE TABLE pending_registrations (
    id uuid PRIMARY KEY,
    username varchar(32),
    email_ciphertext bytea,
    email_nonce bytea,
    email_hmac bytea,
    password_hash text,
    key_version smallint NOT NULL,
    verification_token_hash bytea NOT NULL CHECK (octet_length(verification_token_hash) = 32),
    code_hmac bytea,
    generation integer NOT NULL CHECK (generation > 0),
    failed_attempts smallint NOT NULL DEFAULT 0 CHECK (failed_attempts BETWEEN 0 AND 5),
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    resend_available_at timestamptz NOT NULL,
    registration_expires_at timestamptz NOT NULL,
    consumed_at timestamptz,
    CHECK (
        (consumed_at IS NULL AND username IS NOT NULL AND email_ciphertext IS NOT NULL
         AND email_nonce IS NOT NULL AND email_hmac IS NOT NULL
         AND password_hash IS NOT NULL AND code_hmac IS NOT NULL)
        OR
        (consumed_at IS NOT NULL AND username IS NULL AND email_ciphertext IS NULL
         AND email_nonce IS NULL AND email_hmac IS NULL
         AND password_hash IS NULL AND code_hmac IS NULL)
    )
);
CREATE INDEX idx_pending_registrations_expiry ON pending_registrations (registration_expires_at);
CREATE INDEX idx_pending_registrations_rotation ON pending_registrations (key_version, id)
    WHERE email_ciphertext IS NOT NULL;

CREATE TABLE email_verification_budgets (
    email_hmac bytea PRIMARY KEY,
    window_started_at timestamptz NOT NULL,
    send_count integer NOT NULL CHECK (send_count BETWEEN 0 AND 5),
    next_send_at timestamptz NOT NULL
);

-- ============================================================================
-- 8. RODAS (comunidades) E MEMBROS
-- ============================================================================
CREATE TABLE rodas (
    id uuid PRIMARY KEY,                         -- UUIDv7
    name varchar(64) NOT NULL,
    owner_id uuid NOT NULL REFERENCES users(id),
    channel_id uuid NOT NULL REFERENCES channels(id),
    created_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);

CREATE TABLE roda_members (
    roda_id uuid NOT NULL REFERENCES rodas(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role varchar(20) NOT NULL DEFAULT 'member',   -- 'owner', 'member'
    joined_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (roda_id, user_id)
);

CREATE INDEX idx_roda_members_user_id ON roda_members (user_id);

-- ============================================================================
-- 9. CHAMADAS DE VOZ DA RODA (independentes de `channels`)
-- ============================================================================
CREATE TABLE roda_calls (
    id uuid PRIMARY KEY,                          -- UUIDv7
    roda_id uuid NOT NULL REFERENCES rodas(id) ON DELETE CASCADE,
    name varchar(64) NOT NULL,
    position int NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);

CREATE UNIQUE INDEX idx_roda_calls_name_lower ON roda_calls (roda_id, LOWER(name)) WHERE deleted_at IS NULL;

-- ============================================================================
-- 10. CONVITES POR LINK
-- ============================================================================
CREATE TABLE roda_invites (
    id uuid PRIMARY KEY,                          -- UUIDv7
    roda_id uuid NOT NULL REFERENCES rodas(id) ON DELETE CASCADE,
    code varchar(10) UNIQUE NOT NULL,             -- Crockford base32, 10 chars
    created_by uuid NOT NULL REFERENCES users(id),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    max_uses int,
    uses int NOT NULL DEFAULT 0,
    revoked_at timestamptz
);

-- ============================================================================
-- 11. CONVITES POR NOME DE USUÁRIO (pendentes)
-- ============================================================================
CREATE TABLE roda_invitations (
    id uuid PRIMARY KEY,                          -- UUIDv7
    roda_id uuid NOT NULL REFERENCES rodas(id) ON DELETE CASCADE,
    invitee_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    invited_by uuid NOT NULL REFERENCES users(id),
    created_at timestamptz NOT NULL DEFAULT now(),
    responded_at timestamptz,
    status varchar(10) NOT NULL DEFAULT 'pending' -- 'pending', 'accepted', 'declined'
);

CREATE UNIQUE INDEX idx_roda_invitations_pending ON roda_invitations (roda_id, invitee_id) WHERE status = 'pending';

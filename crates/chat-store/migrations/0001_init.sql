-- ============================================================================
-- 1. USUÁRIOS E AUTENTICAÇÃO
-- ============================================================================
CREATE TABLE users (
    id uuid PRIMARY KEY,                         -- Gerado via UUIDv7 na aplicação
    username varchar(32) NOT NULL,
    
    -- E-mail protegido por Criptografia Tipo A + Blind Index para login/busca
    email_ciphertext bytea NOT NULL,             -- E-mail cifrado (AES-256-GCM / XChaCha20-Poly1305)
    email_nonce bytea NOT NULL,                  -- Nonce único (12 bytes GCM / 24 bytes XChaCha20)
    email_hmac bytea NOT NULL,                   -- HMAC-SHA256(LOWER(email), PEPPER_KEY) para busca exata
    
    email_verified_at timestamptz,
    password_hash text,                          -- Hash Argon2id (NULL se apenas OAuth)
    status varchar(20) NOT NULL DEFAULT 'active',-- 'active', 'suspended', 'banned', 'deleted'
    role varchar(20) NOT NULL DEFAULT 'user',    -- 'user', 'moderator', 'admin'
    
    -- 2FA (TOTP) cifrado na aplicação
    mfa_enabled boolean NOT NULL DEFAULT false,
    mfa_secret_ciphertext bytea,                 -- Segredo TOTP cifrado
    mfa_secret_nonce bytea,
    
    key_version smallint NOT NULL DEFAULT 1,     -- Versão da chave mestra usada nos campos cifrados
    last_login_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);

CREATE UNIQUE INDEX idx_users_username_lower ON users (LOWER(username)) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX idx_users_email_hmac ON users (email_hmac) WHERE deleted_at IS NULL;

-- ============================================================================
-- 2. PERFIS PÚBLICOS (1:1 com users)
-- ============================================================================
CREATE TABLE user_profiles (
    user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    display_name varchar(64) NOT NULL,
    avatar_url text,
    banner_url text,
    bio varchar(280),
    custom_status varchar(100),
    presence_preference varchar(15) NOT NULL DEFAULT 'online', -- 'online', 'idle', 'dnd', 'invisible'
    accent_color char(7),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- ============================================================================
-- 3. VÍNCULOS OAUTH (Login Social)
-- ============================================================================
CREATE TABLE user_oauth_accounts (
    id uuid PRIMARY KEY,                         -- UUIDv7
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider varchar(32) NOT NULL,               -- 'google', 'github', 'discord'
    provider_user_id varchar(255) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (provider, provider_user_id)
);

-- ============================================================================
-- 4. SESSÕES E DISPOSITIVOS (Refresh Tokens)
-- ============================================================================
CREATE TABLE user_sessions (
    id uuid PRIMARY KEY,                         -- UUIDv7 (embutido no JWT)
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    refresh_token_hash bytea UNIQUE NOT NULL,    -- SHA-256 do Refresh Token
    user_agent text,
    ip_address inet,
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX idx_user_sessions_user_id ON user_sessions (user_id) WHERE revoked_at IS NULL;

-- ============================================================================
-- 5. CANAIS / SALAS DE CHAT
-- ============================================================================
CREATE TABLE channels (
    id uuid PRIMARY KEY,                         -- UUIDv7
    type varchar(20) NOT NULL,                   -- 'dm', 'group', 'text_channel'
    name varchar(100),                           -- NULL para DMs 1:1
    last_message_id uuid,                        -- Ponteiro para ordenação rápida da inbox
    last_message_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- ============================================================================
-- 6. MEMBROS DOS CANAIS E LEITURA (N:N)
-- ============================================================================
CREATE TABLE channel_members (
    channel_id uuid NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role varchar(20) NOT NULL DEFAULT 'member',  -- 'owner', 'admin', 'member'
    last_read_message_id uuid,                   -- Controle de mensagens não lidas
    joined_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_id, user_id)
);

CREATE INDEX idx_channel_members_user_id ON channel_members (user_id);

-- ============================================================================
-- 7. MENSAGENS DO CHAT (Tabela Única + Criptografia Tipo A)
-- ============================================================================
CREATE TABLE messages (
    id uuid PRIMARY KEY,                         -- UUIDv7 (garante ordem cronológica e preparo p/ ScyllaDB)
    channel_id uuid NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    sender_id uuid REFERENCES users(id) ON DELETE SET NULL,
    
    -- Conteúdo protegido por Criptografia Tipo A
    content_ciphertext bytea,                    -- Mensagem cifrada (AEAD) + Auth Tag embutida
    content_nonce bytea,                         -- Nonce aleatório único gerado a cada envio/edição
    key_version smallint NOT NULL DEFAULT 1,     -- Identifica qual chave decifra esta linha
    
    -- Metadados de anexos cifrados (URLs, nomes de arquivo, chaves de mídia)
    attachments_ciphertext bytea,
    attachments_nonce bytea,
    
    reply_to_id uuid REFERENCES messages(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    edited_at timestamptz,
    deleted_at timestamptz                       -- Soft delete (NULL = ativa)
);

-- Índice principal para paginação por cursor do histórico de qualquer sala
CREATE INDEX idx_messages_channel_timeline ON messages (channel_id, id DESC) WHERE deleted_at IS NULL;

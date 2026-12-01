//! Roda (community) repository: rodas, members, voice calls, invite links and
//! username invitations, plus per-channel read tracking.
//!
//! A roda owns exactly one `channels` row (its text chat) and any number of
//! `roda_calls` rows (its voice calls); the two are independent -- adding or
//! removing a call never touches `channels`.

use rand::RngCore;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::RepoError;

/// A voice call that belongs to a roda. Independent of `channels`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: Uuid,
    pub roda_id: Uuid,
    pub name: String,
    pub position: i32,
}

/// A roda (community), as seen by a particular caller: `member_count` and
/// `role` are relative to the user who asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roda {
    pub id: Uuid,
    pub name: String,
    pub owner_id: Uuid,
    pub channel_id: Uuid,
    pub member_count: i64,
    pub role: String,
    pub calls: Vec<Call>,
}

/// A freshly minted invite link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteLink {
    pub code: String,
    pub expires_at: OffsetDateTime,
}

/// What an invite link resolves to before it is redeemed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitePreview {
    pub roda_name: String,
    pub member_count: i64,
}

/// A pending (or resolved) username invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub id: Uuid,
    pub roda_id: Uuid,
    pub roda_name: String,
    pub invitee_id: Uuid,
    pub invited_by: Uuid,
    pub invited_by_name: String,
    pub status: String,
}

/// A roda member, as shown in its member list (API layer only; never carries email).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub user_id: Uuid,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub avatar_key: Option<String>,
}

/// Errors specific to invite links and username invitations. Kept distinct from
/// `RepoError` because each variant maps to a different HTTP status at the API layer
/// (404/409/410) rather than a generic failure.
#[derive(Debug, thiserror::Error)]
pub enum InviteError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("not found")]
    NotFound,
    #[error("user not found")]
    UserNotFound,
    #[error("invite expired")]
    Expired,
    #[error("invite revoked")]
    Revoked,
    #[error("invite exhausted")]
    Exhausted,
    #[error("roda deleted")]
    RodaDeleted,
    #[error("already a member")]
    AlreadyMember,
    #[error("already invited")]
    AlreadyInvited,
    #[error("cannot invite yourself")]
    SelfInvite,
    #[error("forbidden")]
    Forbidden,
}

impl From<RepoError> for InviteError {
    fn from(err: RepoError) -> Self {
        match err {
            RepoError::Db(err) => InviteError::Db(err),
            RepoError::NotFound => InviteError::NotFound,
            RepoError::Forbidden => InviteError::Forbidden,
            // The helpers this conversion is used with (`add_member_tx`, `load_roda`)
            // never actually produce the other `RepoError` variants; this arm only
            // exists so the `?` operator type-checks.
            _ => InviteError::Db(sqlx::Error::RowNotFound),
        }
    }
}

/// Crockford base32 alphabet (excludes I, L, O, U to avoid visual ambiguity).
const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Generates a 10-character invite code from the OS CSPRNG. Each byte is reduced modulo
/// 32 (unbiased, since 256 is an exact multiple of 32) and mapped through the Crockford
/// alphabet.
fn generate_invite_code() -> String {
    let mut bytes = [0u8; 10];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|b| CROCKFORD_ALPHABET[(*b % 32) as usize] as char)
        .collect()
}

/// Returns `true` if `err` is a unique-violation (SQLSTATE 23505) on `constraint`.
fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
    if let sqlx::Error::Database(db_err) = err {
        db_err.code().as_deref() == Some("23505") && db_err.constraint() == Some(constraint)
    } else {
        false
    }
}

/// Lists a roda's live calls, ordered by position. Public counterpart of `load_calls`
/// for callers outside this module (e.g. `server`'s presence routes) that need a single
/// roda's calls without the rest of `Roda` (member count, caller role).
pub async fn list_calls(pool: &PgPool, roda_id: Uuid) -> Result<Vec<Call>, RepoError> {
    load_calls(pool, roda_id).await
}

/// Loads a roda's live calls, ordered by position.
async fn load_calls(pool: &PgPool, roda_id: Uuid) -> Result<Vec<Call>, RepoError> {
    let rows: Vec<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT id, name, position FROM roda_calls WHERE roda_id = $1 AND deleted_at IS NULL \
         ORDER BY position",
    )
    .bind(roda_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(id, name, position)| Call {
            id,
            roda_id,
            name,
            position,
        })
        .collect())
}

/// Counts the live members of a roda.
async fn member_count(pool: &PgPool, roda_id: Uuid) -> Result<i64, RepoError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roda_members WHERE roda_id = $1")
        .bind(roda_id)
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Builds the full `Roda` view (member count, caller's role, ordered calls) for an
/// already-known, non-deleted roda id.
async fn load_roda(pool: &PgPool, roda_id: Uuid, caller_role: String) -> Result<Roda, RepoError> {
    let (name, owner_id, channel_id): (String, Uuid, Uuid) =
        sqlx::query_as("SELECT name, owner_id, channel_id FROM rodas WHERE id = $1")
            .bind(roda_id)
            .fetch_one(pool)
            .await?;
    let member_count = member_count(pool, roda_id).await?;
    let calls = load_calls(pool, roda_id).await?;

    Ok(Roda {
        id: roda_id,
        name,
        owner_id,
        channel_id,
        member_count,
        role: caller_role,
        calls,
    })
}

/// Creates a roda in a single transaction: a `channels` row (`type = 'text_channel'`),
/// the `rodas` row, the owner's `roda_members`/`channel_members` rows, and a default
/// voice call named `Geral` at position 0.
pub async fn create_roda(pool: &PgPool, owner: Uuid, name: &str) -> Result<Roda, RepoError> {
    let channel_id = Uuid::now_v7();
    let roda_id = Uuid::now_v7();
    let call_id = Uuid::now_v7();

    let mut tx = pool.begin().await?;

    sqlx::query("INSERT INTO channels (id, type, name) VALUES ($1, 'text_channel', $2)")
        .bind(channel_id)
        .bind(name)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO rodas (id, name, owner_id, channel_id) VALUES ($1, $2, $3, $4)")
        .bind(roda_id)
        .bind(name)
        .bind(owner)
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO roda_members (roda_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(roda_id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO channel_members (channel_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(channel_id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO roda_calls (id, roda_id, name, position) VALUES ($1, $2, 'Geral', 0)")
        .bind(call_id)
        .bind(roda_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Roda {
        id: roda_id,
        name: name.to_string(),
        owner_id: owner,
        channel_id,
        member_count: 1,
        role: "owner".to_string(),
        calls: vec![Call {
            id: call_id,
            roda_id,
            name: "Geral".to_string(),
            position: 0,
        }],
    })
}

/// Adds a voice call to a roda. Owner-only (checked here, not trusted from the caller);
/// never touches `channels`. Appends at `max(position) + 1`. Names are unique within a
/// roda, case-insensitively, among live calls.
pub async fn add_call(pool: &PgPool, roda: Uuid, by: Uuid, name: &str) -> Result<Call, RepoError> {
    let mut tx = pool.begin().await?;

    let role: Option<String> = sqlx::query_scalar(
        "SELECT rm.role FROM roda_members rm JOIN rodas r ON r.id = rm.roda_id \
         WHERE rm.roda_id = $1 AND rm.user_id = $2 AND r.deleted_at IS NULL",
    )
    .bind(roda)
    .bind(by)
    .fetch_optional(&mut *tx)
    .await?;

    match role.as_deref() {
        Some("owner") => {}
        Some(_) => return Err(RepoError::Forbidden),
        None => return Err(RepoError::NotFound),
    }

    let next_position: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM roda_calls WHERE roda_id = $1 \
         AND deleted_at IS NULL",
    )
    .bind(roda)
    .fetch_one(&mut *tx)
    .await?;

    let call_id = Uuid::now_v7();

    sqlx::query("INSERT INTO roda_calls (id, roda_id, name, position) VALUES ($1, $2, $3, $4)")
        .bind(call_id)
        .bind(roda)
        .bind(name)
        .bind(next_position)
        .execute(&mut *tx)
        .await
        .map_err(|err| {
            if is_unique_violation(&err, "idx_roda_calls_name_lower") {
                RepoError::DuplicateCallName
            } else {
                RepoError::Db(err)
            }
        })?;

    tx.commit().await?;

    Ok(Call {
        id: call_id,
        roda_id: roda,
        name: name.to_string(),
        position: next_position,
    })
}

/// Soft-deletes a voice call. Owner-only; refuses to remove the last live call
/// (`RepoError::LastCall`). Never touches `channels` or `messages`.
pub async fn remove_call(pool: &PgPool, call: Uuid, by: Uuid) -> Result<Uuid, RepoError> {
    let mut tx = pool.begin().await?;

    let roda_id: Option<Uuid> =
        sqlx::query_scalar("SELECT roda_id FROM roda_calls WHERE id = $1 AND deleted_at IS NULL")
            .bind(call)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(roda_id) = roda_id else {
        return Err(RepoError::NotFound);
    };

    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda_id)
            .bind(by)
            .fetch_optional(&mut *tx)
            .await?;

    match role.as_deref() {
        Some("owner") => {}
        Some(_) => return Err(RepoError::Forbidden),
        None => return Err(RepoError::Forbidden),
    }

    let live_calls: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM roda_calls WHERE roda_id = $1 AND deleted_at IS NULL",
    )
    .bind(roda_id)
    .fetch_one(&mut *tx)
    .await?;

    if live_calls <= 1 {
        return Err(RepoError::LastCall);
    }

    sqlx::query("UPDATE roda_calls SET deleted_at = now() WHERE id = $1")
        .bind(call)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(roda_id)
}

/// Looks up a single live call by id.
pub async fn get_call(pool: &PgPool, call: Uuid) -> Result<Option<Call>, RepoError> {
    let row: Option<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT roda_id, name, position FROM roda_calls WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(call)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(roda_id, name, position)| Call {
        id: call,
        roda_id,
        name,
        position,
    }))
}

/// Lists the (non-deleted) rodas `user` belongs to, each with its member count, the
/// caller's role, and its ordered live calls.
pub async fn list_rodas(pool: &PgPool, user: Uuid) -> Result<Vec<Roda>, RepoError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT r.id, rm.role FROM rodas r JOIN roda_members rm ON rm.roda_id = r.id \
         WHERE rm.user_id = $1 AND r.deleted_at IS NULL ORDER BY r.created_at",
    )
    .bind(user)
    .fetch_all(pool)
    .await?;

    let mut rodas = Vec::with_capacity(rows.len());
    for (roda_id, role) in rows {
        rodas.push(load_roda(pool, roda_id, role).await?);
    }
    Ok(rodas)
}

/// Returns the caller's role in a (non-deleted) roda, or `None` if they are not a member
/// or the roda doesn't exist / is deleted.
pub async fn get_member_role(
    pool: &PgPool,
    roda: Uuid,
    user: Uuid,
) -> Result<Option<String>, RepoError> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT rm.role FROM roda_members rm JOIN rodas r ON r.id = rm.roda_id \
         WHERE rm.roda_id = $1 AND rm.user_id = $2 AND r.deleted_at IS NULL",
    )
    .bind(roda)
    .bind(user)
    .fetch_optional(pool)
    .await?;
    Ok(role)
}

/// `true` if `a` and `b` are both (live) members of at least one common, non-deleted
/// roda (order-independent; `a == b` is always `true` provided `a` is a member of any
/// roda). Used to gate avatar visibility to roda-mates (and the owner, checked
/// separately by the caller).
pub async fn shares_roda(pool: &PgPool, a: Uuid, b: Uuid) -> Result<bool, RepoError> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM roda_members rm1 \
         JOIN roda_members rm2 ON rm2.roda_id = rm1.roda_id \
         JOIN rodas r ON r.id = rm1.roda_id \
         WHERE rm1.user_id = $1 AND rm2.user_id = $2 AND r.deleted_at IS NULL \
         LIMIT 1",
    )
    .bind(a)
    .bind(b)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

/// Lists a (live) roda's members -- username, display name, role and avatar key -- for
/// the member list endpoint. Excludes soft-deleted users. Never reads `email*` columns.
pub async fn list_members(pool: &PgPool, roda: Uuid) -> Result<Vec<Member>, RepoError> {
    let rows: Vec<(Uuid, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.username, p.display_name, rm.role, p.avatar_url \
         FROM roda_members rm \
         JOIN users u ON u.id = rm.user_id \
         JOIN user_profiles p ON p.user_id = u.id \
         WHERE rm.roda_id = $1 AND u.deleted_at IS NULL \
         ORDER BY rm.joined_at",
    )
    .bind(roda)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(user_id, username, display_name, role, avatar_key)| Member {
                user_id,
                username,
                display_name,
                role,
                avatar_key,
            },
        )
        .collect())
}

/// Adds `user` as a plain member of `roda` (and its text channel), idempotently.
/// Returns `false` when the user was already a member (no row was inserted, no use was
/// implied), `true` when a new membership was created.
async fn add_member_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    roda: Uuid,
    user: Uuid,
) -> Result<bool, RepoError> {
    let channel_id: Uuid = sqlx::query_scalar("SELECT channel_id FROM rodas WHERE id = $1")
        .bind(roda)
        .fetch_one(&mut **tx)
        .await?;

    let inserted = sqlx::query(
        "INSERT INTO roda_members (roda_id, user_id) VALUES ($1, $2) \
         ON CONFLICT (roda_id, user_id) DO NOTHING",
    )
    .bind(roda)
    .bind(user)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        > 0;

    if inserted {
        sqlx::query(
            "INSERT INTO channel_members (channel_id, user_id) VALUES ($1, $2) \
             ON CONFLICT (channel_id, user_id) DO NOTHING",
        )
        .bind(channel_id)
        .bind(user)
        .execute(&mut **tx)
        .await?;
    }

    Ok(inserted)
}

/// Adds `user` as a plain member of `roda` (and its text channel), idempotently.
pub async fn add_member(pool: &PgPool, roda: Uuid, user: Uuid) -> Result<bool, RepoError> {
    let mut tx = pool.begin().await?;
    let inserted = add_member_tx(&mut tx, roda, user).await?;
    tx.commit().await?;
    Ok(inserted)
}

/// Removes `user` from `roda` (and its text channel). The owner cannot leave without
/// deleting the roda first (`RepoError::OwnerCannotLeave`).
pub async fn leave_roda(pool: &PgPool, roda: Uuid, user: Uuid) -> Result<(), RepoError> {
    let mut tx = pool.begin().await?;

    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda)
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;

    match role.as_deref() {
        Some("owner") => return Err(RepoError::OwnerCannotLeave),
        Some(_) => {}
        None => return Err(RepoError::NotFound),
    }

    let channel_id: Uuid = sqlx::query_scalar("SELECT channel_id FROM rodas WHERE id = $1")
        .bind(roda)
        .fetch_one(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM roda_members WHERE roda_id = $1 AND user_id = $2")
        .bind(roda)
        .bind(user)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM channel_members WHERE channel_id = $1 AND user_id = $2")
        .bind(channel_id)
        .bind(user)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

/// Soft-deletes a roda. Owner-only; hides it from `list_rodas`, invite redemption,
/// invitations and call management everywhere else.
pub async fn delete_roda(pool: &PgPool, roda: Uuid, by: Uuid) -> Result<(), RepoError> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda)
            .bind(by)
            .fetch_optional(pool)
            .await?;

    match role.as_deref() {
        Some("owner") => {}
        Some(_) => return Err(RepoError::Forbidden),
        None => return Err(RepoError::NotFound),
    }

    sqlx::query("UPDATE rodas SET deleted_at = now() WHERE id = $1 AND deleted_at IS NULL")
        .bind(roda)
        .execute(pool)
        .await?;

    Ok(())
}

/// Creates an invite link. Any current member may create one (membership is checked,
/// not trusted from the caller). Retries on a code collision (23505 on `roda_invites.code`).
pub async fn create_invite_link(
    pool: &PgPool,
    roda: Uuid,
    by: Uuid,
    ttl: Duration,
    max_uses: Option<i32>,
) -> Result<InviteLink, RepoError> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT rm.role FROM roda_members rm JOIN rodas r ON r.id = rm.roda_id \
         WHERE rm.roda_id = $1 AND rm.user_id = $2 AND r.deleted_at IS NULL",
    )
    .bind(roda)
    .bind(by)
    .fetch_optional(pool)
    .await?;
    if role.is_none() {
        return Err(RepoError::Forbidden);
    }

    let expires_at = OffsetDateTime::now_utc() + ttl;
    let id = Uuid::now_v7();

    const MAX_ATTEMPTS: u32 = 10;
    for _ in 0..MAX_ATTEMPTS {
        let code = generate_invite_code();

        let result = sqlx::query(
            "INSERT INTO roda_invites (id, roda_id, code, created_by, expires_at, max_uses) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(roda)
        .bind(&code)
        .bind(by)
        .bind(expires_at)
        .bind(max_uses)
        .execute(pool)
        .await;

        match result {
            Ok(_) => return Ok(InviteLink { code, expires_at }),
            Err(err) if is_unique_violation(&err, "roda_invites_code_key") => continue,
            Err(err) => return Err(RepoError::Db(err)),
        }
    }

    Err(RepoError::Db(sqlx::Error::RowNotFound))
}

/// Raw shape of an invite row joined with its roda's name/deleted_at, as read by
/// `preview_invite`: `(roda_id, expires_at, max_uses, uses, revoked_at, roda_name,
/// roda_deleted_at)`.
type InvitePreviewRow = (
    Uuid,
    OffsetDateTime,
    Option<i32>,
    i32,
    Option<OffsetDateTime>,
    String,
    Option<OffsetDateTime>,
);

/// Previews what an invite code resolves to, without redeeming it.
pub async fn preview_invite(pool: &PgPool, code: &str) -> Result<InvitePreview, InviteError> {
    let row: Option<InvitePreviewRow> = sqlx::query_as(
        "SELECT i.roda_id, i.expires_at, i.max_uses, i.uses, i.revoked_at, r.name, r.deleted_at \
             FROM roda_invites i JOIN rodas r ON r.id = i.roda_id WHERE i.code = $1",
    )
    .bind(code)
    .fetch_optional(pool)
    .await?;

    let Some((roda_id, expires_at, max_uses, uses, revoked_at, roda_name, roda_deleted_at)) = row
    else {
        return Err(InviteError::NotFound);
    };

    check_invite_usable(expires_at, max_uses, uses, revoked_at, roda_deleted_at)?;

    let count = member_count(pool, roda_id).await?;
    Ok(InvitePreview {
        roda_name,
        member_count: count,
    })
}

/// Shared validity checks for an invite row (used by both `preview_invite` and
/// `redeem_invite`), in a fixed precedence: roda deleted, then revoked, then expired,
/// then exhausted.
fn check_invite_usable(
    expires_at: OffsetDateTime,
    max_uses: Option<i32>,
    uses: i32,
    revoked_at: Option<OffsetDateTime>,
    roda_deleted_at: Option<OffsetDateTime>,
) -> Result<(), InviteError> {
    if roda_deleted_at.is_some() {
        return Err(InviteError::RodaDeleted);
    }
    if revoked_at.is_some() {
        return Err(InviteError::Revoked);
    }
    if expires_at < OffsetDateTime::now_utc() {
        return Err(InviteError::Expired);
    }
    if let Some(max_uses) = max_uses {
        if uses >= max_uses {
            return Err(InviteError::Exhausted);
        }
    }
    Ok(())
}

/// Redeems an invite code for `user`. Locks the invite row `FOR UPDATE` so concurrent
/// redemptions of a `max_uses` link are serialized; increments `uses` only when a member
/// row was actually inserted (an already-member redeemer never burns a use).
pub async fn redeem_invite(pool: &PgPool, code: &str, user: Uuid) -> Result<Roda, InviteError> {
    let mut tx = pool.begin().await?;

    /// Raw shape of the locked invite row: `(roda_id, expires_at, max_uses, uses,
    /// revoked_at)`.
    type RedeemRow = (
        Uuid,
        OffsetDateTime,
        Option<i32>,
        i32,
        Option<OffsetDateTime>,
    );

    let row: Option<RedeemRow> = sqlx::query_as(
        "SELECT roda_id, expires_at, max_uses, uses, revoked_at FROM roda_invites \
             WHERE code = $1 FOR UPDATE",
    )
    .bind(code)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((roda_id, expires_at, max_uses, uses, revoked_at)) = row else {
        return Err(InviteError::NotFound);
    };

    let roda_deleted_at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT deleted_at FROM rodas WHERE id = $1")
            .bind(roda_id)
            .fetch_one(&mut *tx)
            .await?;

    check_invite_usable(expires_at, max_uses, uses, revoked_at, roda_deleted_at)?;

    let already_member: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roda_members WHERE roda_id = $1 AND user_id = $2)",
    )
    .bind(roda_id)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if already_member {
        return Err(InviteError::AlreadyMember);
    }

    let inserted = add_member_tx(&mut tx, roda_id, user)
        .await
        .map_err(InviteError::from)?;
    debug_assert!(inserted, "membership was just checked absent above");

    sqlx::query("UPDATE roda_invites SET uses = uses + 1 WHERE code = $1")
        .bind(code)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    load_roda(pool, roda_id, "member".to_string())
        .await
        .map_err(InviteError::from)
}

/// Revokes an invite link. Allowed for the link's creator or the roda's owner, as long
/// as they are still a live member (a creator who has since left the roda cannot
/// revoke it); anyone else is `Forbidden`.
pub async fn revoke_invite(pool: &PgPool, code: &str, by: Uuid) -> Result<(), RepoError> {
    let row: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT roda_id, created_by FROM roda_invites WHERE code = $1")
            .bind(code)
            .fetch_optional(pool)
            .await?;
    let Some((roda_id, created_by)) = row else {
        return Err(RepoError::NotFound);
    };

    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda_id)
            .bind(by)
            .fetch_optional(pool)
            .await?;

    let allowed = match role.as_deref() {
        Some("owner") => true,
        Some(_) => created_by == by,
        None => false,
    };
    if !allowed {
        return Err(RepoError::Forbidden);
    }

    sqlx::query(
        "UPDATE roda_invites SET revoked_at = now() WHERE code = $1 AND revoked_at IS NULL",
    )
    .bind(code)
    .execute(pool)
    .await?;

    Ok(())
}

/// Invites a user to a roda by (case-insensitive) username. `username` is matched via
/// `LOWER(username)`, matching the existing unique index, and ignores soft-deleted users.
pub async fn invite_user(
    pool: &PgPool,
    roda: Uuid,
    by: Uuid,
    username: &str,
) -> Result<Invitation, InviteError> {
    let mut tx = pool.begin().await?;

    let caller_role: Option<String> = sqlx::query_scalar(
        "SELECT rm.role FROM roda_members rm JOIN rodas r ON r.id = rm.roda_id \
         WHERE rm.roda_id = $1 AND rm.user_id = $2 AND r.deleted_at IS NULL",
    )
    .bind(roda)
    .bind(by)
    .fetch_optional(&mut *tx)
    .await?;
    if caller_role.is_none() {
        return Err(InviteError::Forbidden);
    }

    let invitee_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE LOWER(username) = LOWER($1) AND deleted_at IS NULL",
    )
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(invitee_id) = invitee_id else {
        return Err(InviteError::UserNotFound);
    };

    if invitee_id == by {
        return Err(InviteError::SelfInvite);
    }

    let already_member: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roda_members WHERE roda_id = $1 AND user_id = $2)",
    )
    .bind(roda)
    .bind(invitee_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_member {
        return Err(InviteError::AlreadyMember);
    }

    let already_invited: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roda_invitations WHERE roda_id = $1 AND invitee_id = $2 \
         AND status = 'pending')",
    )
    .bind(roda)
    .bind(invitee_id)
    .fetch_one(&mut *tx)
    .await?;
    if already_invited {
        return Err(InviteError::AlreadyInvited);
    }

    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roda_invitations (id, roda_id, invitee_id, invited_by) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(roda)
    .bind(invitee_id)
    .bind(by)
    .execute(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err, "idx_roda_invitations_pending") {
            InviteError::AlreadyInvited
        } else {
            InviteError::Db(err)
        }
    })?;

    let (roda_name,): (String,) = sqlx::query_as("SELECT name FROM rodas WHERE id = $1")
        .bind(roda)
        .fetch_one(&mut *tx)
        .await?;
    let (invited_by_name,): (String,) = sqlx::query_as("SELECT username FROM users WHERE id = $1")
        .bind(by)
        .fetch_one(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Invitation {
        id,
        roda_id: roda,
        roda_name,
        invitee_id,
        invited_by: by,
        invited_by_name,
        status: "pending".to_string(),
    })
}

/// Lists `user`'s pending invitations, newest first.
pub async fn list_invitations(pool: &PgPool, user: Uuid) -> Result<Vec<Invitation>, RepoError> {
    let rows: Vec<(Uuid, Uuid, String, Uuid, String, String)> = sqlx::query_as(
        "SELECT i.id, i.roda_id, r.name, i.invited_by, u.username, i.status \
         FROM roda_invitations i \
         JOIN rodas r ON r.id = i.roda_id \
         JOIN users u ON u.id = i.invited_by \
         WHERE i.invitee_id = $1 AND i.status = 'pending' AND r.deleted_at IS NULL \
         ORDER BY i.created_at DESC",
    )
    .bind(user)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(id, roda_id, roda_name, invited_by, invited_by_name, status)| Invitation {
                id,
                roda_id,
                roda_name,
                invitee_id: user,
                invited_by,
                invited_by_name,
                status,
            },
        )
        .collect())
}

/// Responds to a pending invitation. On acceptance, adds the membership and returns the
/// resulting `Roda`; on decline, returns `None`. The invitation must belong to `user` and
/// still be pending.
pub async fn respond_invitation(
    pool: &PgPool,
    id: Uuid,
    user: Uuid,
    accept: bool,
) -> Result<Option<Roda>, InviteError> {
    let mut tx = pool.begin().await?;

    let row: Option<(Uuid, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT i.roda_id, r.deleted_at FROM roda_invitations i JOIN rodas r ON r.id = i.roda_id \
         WHERE i.id = $1 AND i.invitee_id = $2 AND i.status = 'pending' FOR UPDATE OF i",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((roda_id, roda_deleted_at)) = row else {
        return Err(InviteError::NotFound);
    };
    if roda_deleted_at.is_some() {
        return Err(InviteError::RodaDeleted);
    }

    let status = if accept { "accepted" } else { "declined" };
    sqlx::query("UPDATE roda_invitations SET status = $1, responded_at = now() WHERE id = $2")
        .bind(status)
        .bind(id)
        .execute(&mut *tx)
        .await?;

    if !accept {
        tx.commit().await?;
        return Ok(None);
    }

    add_member_tx(&mut tx, roda_id, user)
        .await
        .map_err(InviteError::from)?;

    tx.commit().await?;

    let roda = load_roda(pool, roda_id, "member".to_string())
        .await
        .map_err(InviteError::from)?;
    Ok(Some(roda))
}

/// Marks a channel as read up to `message` for `user`. Never moves the read pointer
/// backward (relies on UUIDv7 ordering: a smaller id is an older message).
pub async fn mark_read(
    pool: &PgPool,
    channel: Uuid,
    user: Uuid,
    message: Uuid,
) -> Result<(), RepoError> {
    sqlx::query(
        "UPDATE channel_members SET last_read_message_id = $1 \
         WHERE channel_id = $2 AND user_id = $3 \
         AND (last_read_message_id IS NULL OR last_read_message_id < $1)",
    )
    .bind(message)
    .bind(channel)
    .bind(user)
    .execute(pool)
    .await?;

    Ok(())
}

/// Counts messages in `channel` newer than `user`'s last read pointer (or all live
/// messages, if they have never read any), sent by someone other than `user` -- a
/// member's own messages never count toward their own unread badge.
pub async fn unread_count(pool: &PgPool, channel: Uuid, user: Uuid) -> Result<i64, RepoError> {
    let last_read: Option<Uuid> = sqlx::query_scalar(
        "SELECT last_read_message_id FROM channel_members WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(channel)
    .bind(user)
    .fetch_optional(pool)
    .await?
    .flatten();

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE channel_id = $1 AND deleted_at IS NULL \
         AND ($2::uuid IS NULL OR id > $2) AND sender_id IS DISTINCT FROM $3",
    )
    .bind(channel)
    .bind(last_read)
    .bind(user)
    .fetch_one(pool)
    .await?;

    Ok(count)
}

/// Returns the text channel id for a (live) roda, or `None` if it doesn't exist or is
/// soft-deleted.
pub async fn channel_id_for_roda(pool: &PgPool, roda_id: Uuid) -> Result<Option<Uuid>, RepoError> {
    let channel_id: Option<Uuid> =
        sqlx::query_scalar("SELECT channel_id FROM rodas WHERE id = $1 AND deleted_at IS NULL")
            .bind(roda_id)
            .fetch_optional(pool)
            .await?;
    Ok(channel_id)
}

/// Reverse lookup of [`channel_id_for_roda`]: the (live) roda a text channel belongs to,
/// or `None` if the roda doesn't exist / is soft-deleted. Used to resolve which roda a
/// message's membership/events apply to, given only its `channel_id`.
pub async fn roda_id_for_channel(
    pool: &PgPool,
    channel_id: Uuid,
) -> Result<Option<Uuid>, RepoError> {
    let roda_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM rodas WHERE channel_id = $1 AND deleted_at IS NULL")
            .bind(channel_id)
            .fetch_optional(pool)
            .await?;
    Ok(roda_id)
}

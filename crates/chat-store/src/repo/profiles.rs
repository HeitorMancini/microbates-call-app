//! Profile repository: `user_profiles.display_name`/`accent_color`/`avatar_url`.
//!
//! `avatar_url` stores an opaque avatar *file key* (`<uuidv7>.webp`), not a URL; it is
//! exposed to the API layer as `avatar_key` so clients build their own
//! `GET /users/{id}/avatar?v=<avatarKey>` URL.

use sqlx::PgPool;
use uuid::Uuid;

use super::RepoError;

/// A user's editable profile, as read back after a lookup or update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub user_id: Uuid,
    pub display_name: String,
    pub accent_color: Option<String>,
    pub avatar_key: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ProfileRow {
    user_id: Uuid,
    display_name: String,
    accent_color: Option<String>,
    avatar_url: Option<String>,
}

impl From<ProfileRow> for Profile {
    fn from(row: ProfileRow) -> Self {
        Self {
            user_id: row.user_id,
            display_name: row.display_name,
            accent_color: row.accent_color,
            avatar_key: row.avatar_url,
        }
    }
}

/// Validates a display name: trimmed, 1-64 **characters** (not bytes). Returns the
/// trimmed slice.
fn validate_display_name(raw: &str) -> Result<&str, RepoError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > 64 {
        return Err(RepoError::Invalid("displayName"));
    }
    Ok(trimmed)
}

/// Validates an accent color: exactly `#rrggbb` (case-insensitive hex digits).
fn validate_accent_color(raw: &str) -> Result<(), RepoError> {
    let bytes = raw.as_bytes();
    let valid =
        bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit);
    if valid {
        Ok(())
    } else {
        Err(RepoError::Invalid("accentColor"))
    }
}

/// Reads a user's profile. `RepoError::NotFound` if the user has no `user_profiles` row
/// (should not happen for an active account, since `create_user` always inserts one).
pub async fn get_profile(pool: &PgPool, user: Uuid) -> Result<Profile, RepoError> {
    let row = sqlx::query_as::<_, ProfileRow>(
        "SELECT user_id, display_name, accent_color, avatar_url FROM user_profiles \
         WHERE user_id = $1",
    )
    .bind(user)
    .fetch_optional(pool)
    .await?;

    row.map(Profile::from).ok_or(RepoError::NotFound)
}

/// Updates the fields that are `Some`, leaving the rest untouched, and returns the
/// resulting profile.
///
/// `display_name: Some(name)` sets it (validated 1-64 chars); `None` leaves it as-is.
/// `accent: Some(Some(color))` sets a validated `#rrggbb`; `accent: Some(None)` resets it
/// to automatic (`NULL`); `accent: None` leaves it as-is.
pub async fn update_profile(
    pool: &PgPool,
    user: Uuid,
    display_name: Option<&str>,
    accent: Option<Option<&str>>,
) -> Result<Profile, RepoError> {
    let trimmed_name = display_name.map(validate_display_name).transpose()?;
    if let Some(Some(color)) = accent {
        validate_accent_color(color)?;
    }

    let mut tx = pool.begin().await?;

    let current = sqlx::query_as::<_, ProfileRow>(
        "SELECT user_id, display_name, accent_color, avatar_url FROM user_profiles \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(RepoError::NotFound)?;

    let new_name = trimmed_name.unwrap_or(current.display_name.as_str());
    let new_accent = match accent {
        Some(inner) => inner,
        None => current.accent_color.as_deref(),
    };

    sqlx::query("UPDATE user_profiles SET display_name = $2, accent_color = $3 WHERE user_id = $1")
        .bind(user)
        .bind(new_name)
        .bind(new_accent)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Profile {
        user_id: user,
        display_name: new_name.to_string(),
        accent_color: new_accent.map(str::to_string),
        avatar_key: current.avatar_url,
    })
}

/// Sets (or clears, with `key: None`) a user's avatar file key and returns the *previous*
/// key (if any), so the caller can delete the old file only after this commits.
/// `RepoError::NotFound` if the user has no `user_profiles` row.
///
/// Uses an explicit `SELECT ... FOR UPDATE` + `UPDATE` inside one transaction (the same
/// pattern as [`update_profile`]), rather than a single `WITH old AS (SELECT ...) UPDATE
/// ... RETURNING` statement: in that single-statement form, the `old` CTE's SELECT is
/// only evaluated once, against the snapshot taken when the statement starts, *before*
/// the UPDATE acquires its row lock. Two concurrent callers racing for the same row would
/// then both plan against the same "old" value (whichever waits re-checks the UPDATE's
/// `WHERE`/target row via `EvalPlanQual`, but does not re-run the CTE), so the second
/// writer to actually commit could report the *original* value as `previous` even though
/// the first writer's key is already current -- orphaning the first writer's file forever
/// (it's never reported as a `previous` key for any caller to delete). Taking the lock
/// with an explicit `SELECT ... FOR UPDATE` first forces the second transaction to block
/// until the first commits and then read the first transaction's *actual* committed
/// value, so each key in a chain of concurrent updates is reported as `previous` by
/// exactly one caller.
pub async fn set_avatar_key(
    pool: &PgPool,
    user: Uuid,
    key: Option<&str>,
) -> Result<Option<String>, RepoError> {
    let mut tx = pool.begin().await?;

    let previous: Option<String> =
        sqlx::query_scalar("SELECT avatar_url FROM user_profiles WHERE user_id = $1 FOR UPDATE")
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(RepoError::NotFound)?;

    sqlx::query("UPDATE user_profiles SET avatar_url = $2 WHERE user_id = $1")
        .bind(user)
        .bind(key)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(previous)
}

mod common;

use chat_store::repo::rodas::{self, InviteError};
use chat_store::repo::{messages, RepoError};
use common::test_pool;
use sqlx::PgPool;
use std::sync::Arc;
use time::Duration;
use uuid::Uuid;

/// Inserts a bare `users` row directly (bypassing the users repo's email encryption,
/// which isn't relevant to roda repo tests) and returns its id.
async fn create_user(pool: &PgPool, username: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, username, email_ciphertext, email_nonce, email_hmac) \
         VALUES ($1, $2, '\\x00', '\\x00', $3)",
    )
    .bind(id)
    .bind(username)
    .bind(format!("hmac-{username}").into_bytes())
    .execute(pool)
    .await
    .expect("failed to insert test user");
    id
}

#[tokio::test]
async fn create_roda_makes_owner_member_channel_and_default_call() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "alice").await;

    let roda = rodas::create_roda(&pool, owner, "Amigos")
        .await
        .expect("create_roda should succeed");

    assert_eq!(roda.name, "Amigos");
    assert_eq!(roda.owner_id, owner);
    assert_eq!(roda.member_count, 1);
    assert_eq!(roda.role, "owner");
    assert_eq!(roda.calls.len(), 1);
    assert_eq!(roda.calls[0].name, "Geral");
    assert_eq!(roda.calls[0].position, 0);

    let channel_type: String = sqlx::query_scalar("SELECT type FROM channels WHERE id = $1")
        .bind(roda.channel_id)
        .fetch_one(&pool)
        .await
        .expect("channel should exist");
    assert_eq!(channel_type, "text_channel");

    let member_role: String =
        sqlx::query_scalar("SELECT role FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda.id)
            .bind(owner)
            .fetch_one(&pool)
            .await
            .expect("owner should be a roda member");
    assert_eq!(member_role, "owner");

    let channel_member_role: String = sqlx::query_scalar(
        "SELECT role FROM channel_members WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(roda.channel_id)
    .bind(owner)
    .fetch_one(&pool)
    .await
    .expect("owner should be a channel member");
    assert_eq!(channel_member_role, "owner");
}

#[tokio::test]
async fn add_call_creates_no_channel_and_keeps_order() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "bob").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let channels_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM channels")
        .fetch_one(&pool)
        .await
        .expect("count channels");

    let second = rodas::add_call(&pool, roda.id, owner, "Jogos")
        .await
        .expect("add_call should succeed");
    let third = rodas::add_call(&pool, roda.id, owner, "Estudo")
        .await
        .expect("add_call should succeed");

    let channels_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM channels")
        .fetch_one(&pool)
        .await
        .expect("count channels");
    assert_eq!(channels_before, channels_after);

    assert_eq!(second.position, 1);
    assert_eq!(third.position, 2);

    let rodas_listed = rodas::list_rodas(&pool, owner)
        .await
        .expect("list_rodas should succeed");
    let listed = &rodas_listed[0];
    assert_eq!(listed.calls.len(), 3);
    assert_eq!(listed.calls[0].name, "Geral");
    assert_eq!(listed.calls[1].name, "Jogos");
    assert_eq!(listed.calls[2].name, "Estudo");
}

#[tokio::test]
async fn add_call_owner_only_and_unique_name_case_insensitive() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "carol").await;
    let member = create_user(&pool, "dave").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, member)
        .await
        .expect("add_member should succeed");

    let err = rodas::add_call(&pool, roda.id, member, "Novo")
        .await
        .expect_err("non-owner should not be able to add a call");
    assert!(matches!(err, RepoError::Forbidden));

    rodas::add_call(&pool, roda.id, owner, "Novo")
        .await
        .expect("owner should add a call");

    let err = rodas::add_call(&pool, roda.id, owner, "NOVO")
        .await
        .expect_err("duplicate call name (any case) should fail");
    assert!(matches!(err, RepoError::DuplicateCallName));

    let err = rodas::add_call(&pool, roda.id, owner, "geral")
        .await
        .expect_err("duplicate of default call name should fail");
    assert!(matches!(err, RepoError::DuplicateCallName));
}

#[tokio::test]
async fn remove_call_soft_deletes_but_last_call_is_refused() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "erin").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let err = rodas::remove_call(&pool, roda.calls[0].id, owner)
        .await
        .expect_err("removing the only call should be refused");
    assert!(matches!(err, RepoError::LastCall));

    let second = rodas::add_call(&pool, roda.id, owner, "Extra")
        .await
        .expect("add_call should succeed");

    let returned_roda_id = rodas::remove_call(&pool, second.id, owner)
        .await
        .expect("removing a non-last call should succeed");
    assert_eq!(returned_roda_id, roda.id);

    let fetched = rodas::get_call(&pool, second.id)
        .await
        .expect("get_call should succeed");
    assert!(fetched.is_none(), "soft-deleted call must not be returned");

    let still_live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM roda_calls WHERE roda_id = $1 AND deleted_at IS NULL",
    )
    .bind(roda.id)
    .fetch_one(&pool)
    .await
    .expect("count live calls");
    assert_eq!(still_live, 1);
}

#[tokio::test]
async fn removing_call_keeps_chat_messages() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "frank").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    let extra = rodas::add_call(&pool, roda.id, owner, "Extra")
        .await
        .expect("add_call should succeed");

    sqlx::query(
        "INSERT INTO messages (id, channel_id, sender_id, content_ciphertext, content_nonce) \
         VALUES ($1, $2, $3, '\\x00', '\\x00')",
    )
    .bind(Uuid::now_v7())
    .bind(roda.channel_id)
    .bind(owner)
    .execute(&pool)
    .await
    .expect("failed to insert test message");

    rodas::remove_call(&pool, extra.id, owner)
        .await
        .expect("remove_call should succeed");

    let message_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE channel_id = $1 AND deleted_at IS NULL",
    )
    .bind(roda.channel_id)
    .fetch_one(&pool)
    .await
    .expect("count messages");
    assert_eq!(message_count, 1);
}

#[tokio::test]
async fn list_rodas_only_mine_with_member_count() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "grace").await;
    let member = create_user(&pool, "heidi").await;
    let outsider = create_user(&pool, "ivan").await;

    let roda_a = rodas::create_roda(&pool, owner, "A")
        .await
        .expect("create_roda should succeed");
    rodas::create_roda(&pool, outsider, "B")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda_a.id, member)
        .await
        .expect("add_member should succeed");

    let owner_rodas = rodas::list_rodas(&pool, owner)
        .await
        .expect("list_rodas should succeed");
    assert_eq!(owner_rodas.len(), 1);
    assert_eq!(owner_rodas[0].id, roda_a.id);
    assert_eq!(owner_rodas[0].member_count, 2);
    assert_eq!(owner_rodas[0].role, "owner");

    let member_rodas = rodas::list_rodas(&pool, member)
        .await
        .expect("list_rodas should succeed");
    assert_eq!(member_rodas.len(), 1);
    assert_eq!(member_rodas[0].role, "member");

    let outsider_rodas = rodas::list_rodas(&pool, outsider)
        .await
        .expect("list_rodas should succeed");
    assert_eq!(outsider_rodas.len(), 1);
    assert_ne!(outsider_rodas[0].id, roda_a.id);
}

#[tokio::test]
async fn redeem_valid_link_adds_member_and_counts_use() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "judy").await;
    let redeemer = create_user(&pool, "kevin").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let link = rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), Some(5))
        .await
        .expect("create_invite_link should succeed");

    let redeemed = rodas::redeem_invite(&pool, &link.code, redeemer)
        .await
        .expect("redeem_invite should succeed");
    assert_eq!(redeemed.id, roda.id);
    assert_eq!(redeemed.member_count, 2);

    let uses: i32 = sqlx::query_scalar("SELECT uses FROM roda_invites WHERE code = $1")
        .bind(&link.code)
        .fetch_one(&pool)
        .await
        .expect("read uses");
    assert_eq!(uses, 1);

    let role = rodas::get_member_role(&pool, roda.id, redeemer)
        .await
        .expect("get_member_role should succeed");
    assert_eq!(role.as_deref(), Some("member"));
}

#[tokio::test]
async fn redeem_twice_is_already_member_and_does_not_burn_a_use() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "laura").await;
    let redeemer = create_user(&pool, "mallory").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let link = rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), None)
        .await
        .expect("create_invite_link should succeed");

    rodas::redeem_invite(&pool, &link.code, redeemer)
        .await
        .expect("first redeem should succeed");

    let err = rodas::redeem_invite(&pool, &link.code, redeemer)
        .await
        .expect_err("second redeem by the same user should fail");
    assert!(matches!(err, InviteError::AlreadyMember));

    let uses: i32 = sqlx::query_scalar("SELECT uses FROM roda_invites WHERE code = $1")
        .bind(&link.code)
        .fetch_one(&pool)
        .await
        .expect("read uses");
    assert_eq!(uses, 1, "re-redeeming must not burn an extra use");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_redeems_of_max_uses_1_admit_exactly_one() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let pool = Arc::new(pool);
    let owner = create_user(&pool, "nina").await;
    let first_user = create_user(&pool, "oscar").await;
    let second_user = create_user(&pool, "peggy").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let link = rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), Some(1))
        .await
        .expect("create_invite_link should succeed");

    // A two-party barrier releases both redeems at the same instant (rather than a
    // fixed sleep), so they genuinely contend for the invite row's `FOR UPDATE` lock on
    // separate OS threads (`flavor = "multi_thread"`).
    let barrier = Arc::new(tokio::sync::Barrier::new(2));

    let pool_a = pool.clone();
    let code_a = link.code.clone();
    let barrier_a = barrier.clone();
    let handle_a = tokio::spawn(async move {
        barrier_a.wait().await;
        rodas::redeem_invite(&pool_a, &code_a, first_user).await
    });

    let pool_b = pool.clone();
    let code_b = link.code.clone();
    let barrier_b = barrier.clone();
    let handle_b = tokio::spawn(async move {
        barrier_b.wait().await;
        rodas::redeem_invite(&pool_b, &code_b, second_user).await
    });

    let result_a = handle_a.await.expect("task a should not panic");
    let result_b = handle_b.await.expect("task b should not panic");

    let successes = [&result_a, &result_b].iter().filter(|r| r.is_ok()).count();
    assert_eq!(successes, 1, "exactly one concurrent redeem must succeed");

    let failure = if result_a.is_err() {
        &result_a
    } else {
        &result_b
    };
    assert!(matches!(failure, Err(InviteError::Exhausted)));

    let uses: i32 = sqlx::query_scalar("SELECT uses FROM roda_invites WHERE code = $1")
        .bind(&link.code)
        .fetch_one(&*pool)
        .await
        .expect("read uses");
    assert_eq!(uses, 1);
}

#[tokio::test]
async fn revoke_invite_allows_creator_or_owner_but_not_other_members() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "ronda").await;
    let creator_member = create_user(&pool, "stewart").await;
    let other_member = create_user(&pool, "tina").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, creator_member)
        .await
        .expect("add_member should succeed");
    rodas::add_member(&pool, roda.id, other_member)
        .await
        .expect("add_member should succeed");

    // The link's creator (a plain member, not the owner) can revoke their own link.
    let own_link =
        rodas::create_invite_link(&pool, roda.id, creator_member, Duration::hours(1), None)
            .await
            .expect("create_invite_link should succeed");
    rodas::revoke_invite(&pool, &own_link.code, creator_member)
        .await
        .expect("creator should be able to revoke their own link");

    // A different plain member cannot revoke someone else's link.
    let other_link =
        rodas::create_invite_link(&pool, roda.id, creator_member, Duration::hours(1), None)
            .await
            .expect("create_invite_link should succeed");
    let err = rodas::revoke_invite(&pool, &other_link.code, other_member)
        .await
        .expect_err("a non-creator plain member cannot revoke another member's link");
    assert!(matches!(err, RepoError::Forbidden));

    // The owner can revoke a link created by someone else.
    rodas::revoke_invite(&pool, &other_link.code, owner)
        .await
        .expect("owner should be able to revoke any link");

    let revoked_at: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT revoked_at FROM roda_invites WHERE code = $1")
            .bind(&other_link.code)
            .fetch_one(&pool)
            .await
            .expect("read revoked_at");
    assert!(revoked_at.is_some());
}

#[tokio::test]
async fn invite_user_and_create_invite_link_require_caller_membership() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "ursula").await;
    let outsider = create_user(&pool, "vance").await;
    create_user(&pool, "wade").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let err = rodas::invite_user(&pool, roda.id, outsider, "wade")
        .await
        .expect_err("a non-member cannot invite by username");
    assert!(matches!(err, InviteError::Forbidden));

    let err = rodas::create_invite_link(&pool, roda.id, outsider, Duration::hours(1), None)
        .await
        .expect_err("a non-member cannot create an invite link");
    assert!(matches!(err, RepoError::Forbidden));
}

#[tokio::test]
async fn expired_revoked_exhausted_and_deleted_roda_links_have_distinct_errors() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "quentin").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    // Expired.
    let expired_link = rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), None)
        .await
        .expect("create_invite_link should succeed");
    sqlx::query("UPDATE roda_invites SET expires_at = now() - interval '1 hour' WHERE code = $1")
        .bind(&expired_link.code)
        .execute(&pool)
        .await
        .expect("force expiry");
    let redeemer1 = create_user(&pool, "r1").await;
    let err = rodas::redeem_invite(&pool, &expired_link.code, redeemer1)
        .await
        .expect_err("expired link should fail");
    assert!(matches!(err, InviteError::Expired));

    // Revoked.
    let revoked_link = rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), None)
        .await
        .expect("create_invite_link should succeed");
    rodas::revoke_invite(&pool, &revoked_link.code, owner)
        .await
        .expect("revoke_invite should succeed");
    let redeemer2 = create_user(&pool, "r2").await;
    let err = rodas::redeem_invite(&pool, &revoked_link.code, redeemer2)
        .await
        .expect_err("revoked link should fail");
    assert!(matches!(err, InviteError::Revoked));

    // Exhausted.
    let exhausted_link =
        rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), Some(1))
            .await
            .expect("create_invite_link should succeed");
    let redeemer3 = create_user(&pool, "r3").await;
    rodas::redeem_invite(&pool, &exhausted_link.code, redeemer3)
        .await
        .expect("first redeem of max_uses=1 should succeed");
    let redeemer4 = create_user(&pool, "r4").await;
    let err = rodas::redeem_invite(&pool, &exhausted_link.code, redeemer4)
        .await
        .expect_err("exhausted link should fail");
    assert!(matches!(err, InviteError::Exhausted));

    // Roda deleted.
    let deleted_roda_link =
        rodas::create_invite_link(&pool, roda.id, owner, Duration::hours(1), None)
            .await
            .expect("create_invite_link should succeed");
    rodas::delete_roda(&pool, roda.id, owner)
        .await
        .expect("delete_roda should succeed");
    let redeemer5 = create_user(&pool, "r5").await;
    let err = rodas::redeem_invite(&pool, &deleted_roda_link.code, redeemer5)
        .await
        .expect_err("link for a deleted roda should fail");
    assert!(matches!(err, InviteError::RodaDeleted));

    let preview_err = rodas::preview_invite(&pool, &deleted_roda_link.code)
        .await
        .expect_err("preview of a deleted roda's link should fail");
    assert!(matches!(preview_err, InviteError::RodaDeleted));

    let not_found_err = rodas::preview_invite(&pool, "XXXXXXXXXX")
        .await
        .expect_err("unknown code should be NotFound");
    assert!(matches!(not_found_err, InviteError::NotFound));
}

#[tokio::test]
async fn invite_by_username_is_case_insensitive_and_rejects_self_member_duplicate_unknown() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "RobertCase").await;
    let target = create_user(&pool, "SallyCase").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let err = rodas::invite_user(&pool, roda.id, owner, "robertcase")
        .await
        .expect_err("inviting self should fail");
    assert!(matches!(err, InviteError::SelfInvite));

    let invitation = rodas::invite_user(&pool, roda.id, owner, "sallycase")
        .await
        .expect("invite by case-insensitive username should succeed");
    assert_eq!(invitation.invitee_id, target);
    assert_eq!(invitation.roda_id, roda.id);
    assert_eq!(invitation.status, "pending");

    let err = rodas::invite_user(&pool, roda.id, owner, "SallyCase")
        .await
        .expect_err("duplicate pending invite should fail");
    assert!(matches!(err, InviteError::AlreadyInvited));

    let err = rodas::invite_user(&pool, roda.id, owner, "nobody-here")
        .await
        .expect_err("unknown username should fail");
    assert!(matches!(err, InviteError::UserNotFound));

    rodas::add_member(&pool, roda.id, target)
        .await
        .expect("add_member should succeed");
    let another_target = create_user(&pool, "TerryCase").await;
    rodas::invite_user(&pool, roda.id, owner, "terrycase")
        .await
        .expect("inviting a fresh user should succeed");
    let _ = another_target;

    let err = rodas::invite_user(&pool, roda.id, owner, "sallycase")
        .await
        .expect_err("inviting an existing member should fail");
    assert!(matches!(err, InviteError::AlreadyMember));
}

#[tokio::test]
async fn accept_invitation_adds_member_decline_does_not() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "ulysses").await;
    let accepter = create_user(&pool, "victor").await;
    let decliner = create_user(&pool, "wendy").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let accept_invite = rodas::invite_user(&pool, roda.id, owner, "victor")
        .await
        .expect("invite_user should succeed");
    let decline_invite = rodas::invite_user(&pool, roda.id, owner, "wendy")
        .await
        .expect("invite_user should succeed");

    let accepted_roda = rodas::respond_invitation(&pool, accept_invite.id, accepter, true)
        .await
        .expect("accept should succeed")
        .expect("accept returns the roda");
    assert_eq!(accepted_roda.id, roda.id);

    let role = rodas::get_member_role(&pool, roda.id, accepter)
        .await
        .expect("get_member_role should succeed");
    assert_eq!(role.as_deref(), Some("member"));

    let declined = rodas::respond_invitation(&pool, decline_invite.id, decliner, false)
        .await
        .expect("decline should succeed");
    assert!(declined.is_none());

    let role = rodas::get_member_role(&pool, roda.id, decliner)
        .await
        .expect("get_member_role should succeed");
    assert!(role.is_none(), "decliner must not become a member");

    let pending = rodas::list_invitations(&pool, accepter)
        .await
        .expect("list_invitations should succeed");
    assert!(
        pending.is_empty(),
        "resolved invitations are no longer pending"
    );
}

#[tokio::test]
async fn owner_cannot_leave_but_member_can() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "xena").await;
    let member = create_user(&pool, "yusuf").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, member)
        .await
        .expect("add_member should succeed");

    let err = rodas::leave_roda(&pool, roda.id, owner)
        .await
        .expect_err("owner cannot leave");
    assert!(matches!(err, RepoError::OwnerCannotLeave));

    rodas::leave_roda(&pool, roda.id, member)
        .await
        .expect("member should be able to leave");

    let role = rodas::get_member_role(&pool, roda.id, member)
        .await
        .expect("get_member_role should succeed");
    assert!(role.is_none());

    let channel_member: Option<(Uuid,)> = sqlx::query_as(
        "SELECT user_id FROM channel_members WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(roda.channel_id)
    .bind(member)
    .fetch_optional(&pool)
    .await
    .expect("query channel_members");
    assert!(
        channel_member.is_none(),
        "leaving must also leave the text channel"
    );
}

#[tokio::test]
async fn only_owner_deletes_and_deleted_roda_hidden_from_list() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "zoe").await;
    let member = create_user(&pool, "amanda").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, member)
        .await
        .expect("add_member should succeed");

    let err = rodas::delete_roda(&pool, roda.id, member)
        .await
        .expect_err("non-owner cannot delete");
    assert!(matches!(err, RepoError::Forbidden));

    rodas::delete_roda(&pool, roda.id, owner)
        .await
        .expect("owner can delete");

    let owner_rodas = rodas::list_rodas(&pool, owner)
        .await
        .expect("list_rodas should succeed");
    assert!(owner_rodas.is_empty());

    let member_rodas = rodas::list_rodas(&pool, member)
        .await
        .expect("list_rodas should succeed");
    assert!(member_rodas.is_empty());

    let role = rodas::get_member_role(&pool, roda.id, owner)
        .await
        .expect("get_member_role should succeed");
    assert!(role.is_none(), "a deleted roda must hide membership too");
}

#[tokio::test]
async fn unread_counts_after_last_read_and_never_moves_backwards() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "benny").await;
    let reader = create_user(&pool, "cora").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, reader)
        .await
        .expect("add_member should succeed");

    let keyring = test_keyring();
    let mut sent = Vec::new();
    for i in 0..3 {
        let msg = messages::send_message(
            &pool,
            &keyring,
            roda.channel_id,
            owner,
            Some(&format!("msg {i}")),
            None,
            None,
        )
        .await
        .expect("send_message should succeed");
        sent.push(msg);
    }

    let unread = rodas::unread_count(&pool, roda.channel_id, reader)
        .await
        .expect("unread_count should succeed");
    assert_eq!(unread, 3);

    rodas::mark_read(&pool, roda.channel_id, reader, sent[1].id)
        .await
        .expect("mark_read should succeed");

    let unread = rodas::unread_count(&pool, roda.channel_id, reader)
        .await
        .expect("unread_count should succeed");
    assert_eq!(unread, 1);

    // Marking an older message as read must not move the pointer backward.
    rodas::mark_read(&pool, roda.channel_id, reader, sent[0].id)
        .await
        .expect("mark_read should succeed");

    let unread = rodas::unread_count(&pool, roda.channel_id, reader)
        .await
        .expect("unread_count should succeed");
    assert_eq!(unread, 1, "mark_read must never move the pointer backward");

    rodas::mark_read(&pool, roda.channel_id, reader, sent[2].id)
        .await
        .expect("mark_read should succeed");
    let unread = rodas::unread_count(&pool, roda.channel_id, reader)
        .await
        .expect("unread_count should succeed");
    assert_eq!(unread, 0);
}

#[tokio::test]
async fn unread_count_excludes_own_messages() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "dina").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let keyring = test_keyring();
    messages::send_message(
        &pool,
        &keyring,
        roda.channel_id,
        owner,
        Some("hi, this is me"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let unread = rodas::unread_count(&pool, roda.channel_id, owner)
        .await
        .expect("unread_count should succeed");
    assert_eq!(
        unread, 0,
        "a user's own sent messages must never count toward their own unread total"
    );
}

#[tokio::test]
async fn channel_id_and_roda_id_lookups_round_trip() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let owner = create_user(&pool, "erik").await;
    let roda = rodas::create_roda(&pool, owner, "Turma")
        .await
        .expect("create_roda should succeed");

    let channel_id = rodas::channel_id_for_roda(&pool, roda.id)
        .await
        .expect("channel_id_for_roda should succeed")
        .expect("roda should have a channel");
    assert_eq!(channel_id, roda.channel_id);

    let roda_id = rodas::roda_id_for_channel(&pool, roda.channel_id)
        .await
        .expect("roda_id_for_channel should succeed")
        .expect("channel should belong to the roda");
    assert_eq!(roda_id, roda.id);

    assert_eq!(
        rodas::channel_id_for_roda(&pool, Uuid::now_v7())
            .await
            .expect("channel_id_for_roda should succeed"),
        None
    );
}

/// Fixed test keyring: one HMAC key and one data key (version 1). Mirrors `messages.rs`'s
/// test helper, needed here only to post messages for the unread-count test.
fn test_keyring() -> chat_store::keyring::Keyring {
    use base64::Engine;
    use std::collections::HashMap;

    let mut map = HashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    chat_store::keyring::Keyring::from_lookup(move |name| map.get(name).cloned())
        .expect("keyring should load")
}

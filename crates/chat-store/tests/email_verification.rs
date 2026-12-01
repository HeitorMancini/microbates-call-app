mod common;

use chat_store::{crypto, email_verification::*, keyring::Keyring, repo::users};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use sqlx::{Executor, PgPool};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn keys(version_two: bool) -> (Keyring, VerificationKey) {
    let ring = Keyring::from_lookup(|name| match name {
        "APP_DATA_KEY_V1" => Some(hex::encode([9; 32])),
        "APP_DATA_KEY_V2" if version_two => Some(hex::encode([13; 32])),
        "APP_HMAC_KEY" => Some(hex::encode([5; 32])),
        _ => None,
    })
    .unwrap();
    let key = VerificationKey::from_lookup(|_| Some(hex::encode([18; 32]))).unwrap();
    (ring, key)
}

async fn begin(
    pool: &PgPool,
    ring: &Keyring,
    key: &VerificationKey,
    email: &str,
    now: OffsetDateTime,
) -> PendingDelivery {
    begin_registration(
        pool,
        ring,
        key,
        RegistrationInput {
            username: "amigo",
            email,
            password_hash: "test-only-password-hash",
        },
        now,
    )
    .await
    .unwrap()
}

async fn verify(
    pool: &PgPool,
    ring: &Keyring,
    key: &VerificationKey,
    d: &PendingDelivery,
    token: &str,
    code: &str,
    now: OffsetDateTime,
) -> Result<VerifiedRegistration, VerificationError> {
    verify_registration(
        pool,
        ring,
        key,
        d.meta.id,
        token,
        d.meta.generation,
        code,
        now,
    )
    .await
}

async fn counts(pool: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM users), (SELECT count(*) FROM user_profiles), (SELECT count(*) FROM user_sessions)")
        .fetch_one(pool).await.unwrap()
}

fn code_hash(id: Uuid, generation: i32, code: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&[18; 32]).unwrap();
    mac.update(b"email-verification:v1");
    mac.update(id.as_bytes());
    mac.update(&generation.to_be_bytes());
    mac.update(code.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

#[tokio::test]
async fn pendencia_nao_cria_conta_e_confirmacao_promove_atomicamente() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, " AMIGO@EXAMPLE.COM ", now).await;
    assert_eq!(counts(&pool).await, (0, 0, 0));
    let token = d.verification_token.as_deref().unwrap();
    let hash: Vec<u8> =
        sqlx::query_scalar("SELECT code_hmac FROM pending_registrations WHERE id=$1")
            .bind(d.meta.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(hash, code_hash(d.meta.id, 1, &d.code));
    let confirmed = verify(&pool, &ring, &key, &d, token, &d.code, now)
        .await
        .unwrap();
    assert_eq!(counts(&pool).await, (1, 1, 1));
    assert_eq!(confirmed.user.email, "amigo@example.com");
    assert_eq!(confirmed.user.email_verified_at, Some(now));
    assert!(confirmed.user.email_verification_required);
    assert!(verify(&pool, &ring, &key, &d, token, &d.code, now)
        .await
        .is_err_and(|e| matches!(e, VerificationError::Consumed)));
    let cleared: bool = sqlx::query_scalar("SELECT email_ciphertext IS NULL AND email_nonce IS NULL AND password_hash IS NULL AND code_hmac IS NULL FROM pending_registrations WHERE id=$1").bind(d.meta.id).fetch_one(&pool).await.unwrap();
    assert!(cleared);
}

#[tokio::test]
async fn token_invalido_nao_consume_tentativas() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    for _ in 0..8 {
        assert!(matches!(
            verify(&pool, &ring, &key, &d, "invalid", "123456", now).await,
            Err(VerificationError::Invalid)
        ));
    }
    let attempts: i16 =
        sqlx::query_scalar("SELECT failed_attempts FROM pending_registrations WHERE id=$1")
            .bind(d.meta.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(attempts, 0);
    verify(
        &pool,
        &ring,
        &key,
        &d,
        d.verification_token.as_deref().unwrap(),
        &d.code,
        now,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn codigo_zero_inicial_e_hmac_escopado() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    sqlx::query("UPDATE pending_registrations SET code_hmac=$1 WHERE id=$2")
        .bind(code_hash(d.meta.id, 2, "000123"))
        .bind(d.meta.id)
        .execute(&pool)
        .await
        .unwrap();
    let token = d.verification_token.as_deref().unwrap();
    assert!(matches!(
        verify(&pool, &ring, &key, &d, token, "000123", now).await,
        Err(VerificationError::Invalid)
    ));
    sqlx::query("UPDATE pending_registrations SET code_hmac=$1 WHERE id=$2")
        .bind(code_hash(Uuid::now_v7(), 1, "000123"))
        .bind(d.meta.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        verify(&pool, &ring, &key, &d, token, "000123", now).await,
        Err(VerificationError::Invalid)
    ));
    sqlx::query("UPDATE pending_registrations SET code_hmac=$1 WHERE id=$2")
        .bind(code_hash(d.meta.id, 1, "000123"))
        .bind(d.meta.id)
        .execute(&pool)
        .await
        .unwrap();
    verify(&pool, &ring, &key, &d, token, "000123", now)
        .await
        .unwrap();
}

#[tokio::test]
async fn reenviar_invalida_geracao_sem_zerar_erros() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    let token = d.verification_token.as_deref().unwrap();
    let wrong = if d.code == "000000" {
        "000001"
    } else {
        "000000"
    };
    assert!(matches!(
        verify(&pool, &ring, &key, &d, token, wrong, now).await,
        Err(VerificationError::Invalid)
    ));
    let next = resend_registration(
        &pool,
        &ring,
        &key,
        d.meta.id,
        token,
        1,
        now + Duration::seconds(60),
    )
    .await
    .unwrap();
    assert_eq!(next.meta.generation, 2);
    assert!(next.verification_token.is_none());
    assert_ne!(d.code, next.code);
    assert!(
        matches!(verify(&pool, &ring, &key, &d, token, &d.code, now + Duration::seconds(60)).await, Err(VerificationError::Superseded(m)) if m.generation == 2)
    );
    let attempts: i16 =
        sqlx::query_scalar("SELECT failed_attempts FROM pending_registrations WHERE id=$1")
            .bind(d.meta.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(attempts, 1);
    verify(
        &pool,
        &ring,
        &key,
        &next,
        token,
        &next.code,
        now + Duration::seconds(60),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn geracao_obsoleta_devolve_metadados_sem_novo_envio() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    let token = d.verification_token.as_deref().unwrap();
    let next = resend_registration(
        &pool,
        &ring,
        &key,
        d.meta.id,
        token,
        1,
        now + Duration::minutes(1),
    )
    .await
    .unwrap();
    assert!(
        matches!(resend_registration(&pool, &ring, &key, d.meta.id, token, 1, now + Duration::minutes(2)).await, Err(VerificationError::Superseded(m)) if m.generation == next.meta.generation && m.expires_at == next.meta.expires_at)
    );
    let sent: i32 = sqlx::query_scalar("SELECT send_count FROM email_verification_budgets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sent, 2);
}

#[tokio::test]
async fn quinta_falha_bloqueia_inclusive_codigo_correto() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    let token = d.verification_token.as_deref().unwrap();
    let wrong = if d.code == "000000" {
        "000001"
    } else {
        "000000"
    };
    for _ in 0..5 {
        assert!(verify(&pool, &ring, &key, &d, token, wrong, now)
            .await
            .is_err());
    }
    assert!(matches!(
        verify(&pool, &ring, &key, &d, token, &d.code, now).await,
        Err(VerificationError::Locked)
    ));
    assert_eq!(counts(&pool).await, (0, 0, 0));
}

#[tokio::test]
async fn duas_confirmacoes_criam_uma_sessao() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    let token = d.verification_token.as_deref().unwrap();
    let (a, b) = tokio::join!(
        verify(&pool, &ring, &key, &d, token, &d.code, now),
        verify(&pool, &ring, &key, &d, token, &d.code, now)
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(VerificationError::Consumed)) | (Err(VerificationError::Consumed), Ok(_))
    ));
    assert_eq!(counts(&pool).await, (1, 1, 1));
}

#[tokio::test]
async fn rollback_nao_deixa_usuario_parcial() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    pool.execute("CREATE FUNCTION fail_profile() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'fixture failure'; END $$").await.unwrap();
    pool.execute("CREATE TRIGGER fail_profile BEFORE INSERT ON user_profiles FOR EACH ROW EXECUTE FUNCTION fail_profile()").await.unwrap();
    assert!(verify(
        &pool,
        &ring,
        &key,
        &d,
        d.verification_token.as_deref().unwrap(),
        &d.code,
        now
    )
    .await
    .is_err());
    assert_eq!(counts(&pool).await, (0, 0, 0));
}

#[tokio::test]
async fn cinco_envios_contam_novos_ids_e_reinicios() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let now = OffsetDateTime::now_utc();
    for i in 0..5 {
        let (ring, key) = keys(false);
        begin(
            &pool,
            &ring,
            &key,
            " AMIGO@EXAMPLE.COM ",
            now + Duration::minutes(i * 2),
        )
        .await;
    }
    let (ring, key) = keys(false);
    let result = begin_registration(
        &pool,
        &ring,
        &key,
        RegistrationInput {
            username: "outro",
            email: "amigo@example.com",
            password_hash: "fixture",
        },
        now + Duration::minutes(10),
    )
    .await;
    assert!(matches!(
        result,
        Err(VerificationError::RateLimited {
            retry_after_seconds: 3000
        })
    ));
    begin(
        &pool,
        &ring,
        &key,
        "amigo@example.com",
        now + Duration::hours(1),
    )
    .await;
}

#[tokio::test]
async fn cooldown_e_expiracao_usam_agora_do_servidor() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    let token = d.verification_token.as_deref().unwrap();
    assert!(matches!(
        resend_registration(
            &pool,
            &ring,
            &key,
            d.meta.id,
            token,
            1,
            now + Duration::seconds(59)
        )
        .await,
        Err(VerificationError::RateLimited {
            retry_after_seconds: 1
        })
    ));
    assert!(matches!(
        verify(
            &pool,
            &ring,
            &key,
            &d,
            token,
            &d.code,
            now + Duration::minutes(10)
        )
        .await,
        Err(VerificationError::CodeExpired)
    ));
    let next = resend_registration(
        &pool,
        &ring,
        &key,
        d.meta.id,
        token,
        1,
        now + Duration::minutes(10),
    )
    .await
    .unwrap();
    assert_eq!(
        next.meta.expires_at.unix_timestamp_nanos() / 1_000,
        (now + Duration::minutes(20)).unix_timestamp_nanos() / 1_000
    );
    assert!(matches!(
        verify(
            &pool,
            &ring,
            &key,
            &next,
            token,
            &next.code,
            now + Duration::hours(24)
        )
        .await,
        Err(VerificationError::RegistrationExpired)
    ));
}

#[tokio::test]
async fn email_pendente_usa_aad_e_key_version_corretos() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(true);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, " AMIGO@EXAMPLE.COM ", now).await;
    let (v, nonce, cipher): (i16, Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT key_version,email_nonce,email_ciphertext FROM pending_registrations WHERE id=$1",
    )
    .bind(d.meta.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(v, 2);
    assert_eq!(
        crypto::open(
            &ring,
            v,
            &nonce,
            &cipher,
            &crypto::aad_pending_registration_email(d.meta.id)
        )
        .unwrap(),
        b"amigo@example.com"
    );
    assert!(crypto::open(&ring, v, &nonce, &cipher, &crypto::aad_email(d.meta.id)).is_err());
    let debug = format!("{d:?}");
    for secret in [
        &d.code,
        d.verification_token.as_ref().unwrap(),
        &d.recipient,
    ] {
        assert!(!debug.contains(secret));
    }
}

#[tokio::test]
async fn limpeza_nao_remove_usuarios() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let (ring, key) = keys(false);
    let now = OffsetDateTime::now_utc();
    let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
    verify(
        &pool,
        &ring,
        &key,
        &d,
        d.verification_token.as_deref().unwrap(),
        &d.code,
        now,
    )
    .await
    .unwrap();
    assert!(
        cleanup_expired(&pool, now + Duration::hours(25))
            .await
            .unwrap()
            >= 1
    );
    assert_eq!(counts(&pool).await, (1, 1, 1));
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM pending_registrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0);
}

#[tokio::test]
async fn reaplicar_migrator_preserva_flags_e_datas() {
    let Some(pool) = common::test_pool_up_to(2).await else {
        return;
    };
    let (ring, _) = keys(false);
    let id = Uuid::now_v7();
    let sealed = crypto::seal(&ring, b"legacy@example.com", &crypto::aad_email(id));
    sqlx::query("INSERT INTO users (id,username,email_ciphertext,email_nonce,email_hmac,key_version) VALUES ($1,'legacy',$2,$3,$4,1)")
        .bind(id).bind(sealed.ciphertext).bind(sealed.nonce.to_vec()).bind(ring.email_blind_index("legacy@example.com").to_vec()).execute(&pool).await.unwrap();
    let session_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO user_sessions (id,user_id,refresh_token_hash,expires_at) VALUES ($1,$2,$3,$4)",
    )
    .bind(session_id)
    .bind(id)
    .bind(vec![42u8; 32])
    .bind(OffsetDateTime::now_utc() + Duration::days(30))
    .execute(&pool)
    .await
    .unwrap();
    chat_store::MIGRATOR.run(&pool).await.unwrap();
    let fresh = users::create_user(
        &pool,
        &ring,
        users::NewUser {
            username: "fresh",
            email: "fresh@example.com",
            password_hash: None,
        },
    )
    .await
    .unwrap();
    chat_store::MIGRATOR.run(&pool).await.unwrap();
    let legacy: (bool, Option<OffsetDateTime>) = sqlx::query_as(
        "SELECT email_verification_required,email_verified_at FROM users WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(legacy, (false, None));
    assert!(chat_store::sessions::session_is_active(&pool, session_id)
        .await
        .unwrap());
    assert!(fresh.email_verification_required);
    assert!(fresh.email_verified_at.is_none());
}

#[tokio::test]
async fn corrida_de_unicidade_preserva_credenciais_da_conta_real() {
    for same_email in [true, false] {
        let Some(pool) = common::test_pool().await else {
            return;
        };
        let (ring, key) = keys(false);
        let now = OffsetDateTime::now_utc();
        let d = begin(&pool, &ring, &key, "amigo@example.com", now).await;
        let email = if same_email {
            "amigo@example.com"
        } else {
            "real@example.com"
        };
        let username = if same_email { "real" } else { "amigo" };
        users::create_user(
            &pool,
            &ring,
            users::NewUser {
                username,
                email,
                password_hash: Some("original-credentials"),
            },
        )
        .await
        .unwrap();
        let result = verify(
            &pool,
            &ring,
            &key,
            &d,
            d.verification_token.as_deref().unwrap(),
            &d.code,
            now,
        )
        .await;
        assert!(matches!(
            result,
            Err(VerificationError::DuplicateEmail | VerificationError::DuplicateUsername)
        ));
        assert_eq!(counts(&pool).await, (1, 1, 0));
        assert_eq!(
            users::find_by_email(&pool, &ring, email)
                .await
                .unwrap()
                .unwrap()
                .password_hash
                .as_deref(),
            Some("original-credentials")
        );
    }
}

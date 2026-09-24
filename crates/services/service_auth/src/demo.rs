//! Demo: multi-tenant roles and perms aggregation.
//!
//! Создаёт двух тенантов, в каждом по 2-3 роли с разными PermMask,
//! юзера, привязывает роли через `user_roles`, считает итоговые perms,
//! убирает одну роль и снова считает.
//!
//! Проверяет, что роли одного тенанта не видны в другом.

use chrono::Utc;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::sqlx::PgPool;

use crate::db::models::role::{DbRole, DbRolePerms};
use crate::db::models::tenant::DbTenant;
use crate::db::models::user::DbUser;
use crate::db::models::user_roles::{DbUserRole, DbUserRoleId};
use crate::error::Result;
use crate::services::UserService;

/// Helper: берёт perms юзера напрямую через модели (без UserService),
/// чтобы demo не зависело от пароля. Использует те же шаги, что
/// `UserService::aggregate_user_perms`.
async fn user_perms(pool: &PgPool, tenant_id: TenantId, user_id: UserId) -> Result<PermMask> {
    let links =
        DbUserRoleId::find_all_by_user_id(pool, tenant_id.as_u32() as i64, user_id.as_uuid())
            .await?;

    if links.is_empty() {
        return Ok(PermMask::none());
    }

    let all = DbRolePerms::find_all_in_scope(pool, tenant_id.as_u32() as i64).await?;
    let mut mask = PermMask::none();
    for link in links {
        if let Some(role) = all.iter().find(|r| r.id == link.role_id) {
            mask = mask | PermMask::from_bytes(role.perms);
        }
    }
    Ok(mask)
}

fn bits(mask: PermMask) -> String {
    // Печатаем младшие 8 бит для читаемости; для demo этого хватит.
    let v = mask.to_bits();
    format!("{:016b} (0x{:032x})", (v & 0xFF) as u8, v)
}

pub async fn run(pool: &PgPool) -> Result<()> {
    tracing::info!("════════ DEMO: multi-tenant roles ════════");

    // ---------- cleanup (dev only) ----------
    // user_roles ссылается на users и roles через FK с ON DELETE CASCADE,
    // поэтому порядок: user_roles → users/roles → tenants.
    sqlx::query("DELETE FROM user_roles").execute(pool).await?;
    sqlx::query("DELETE FROM users").execute(pool).await?;
    sqlx::query("DELETE FROM roles").execute(pool).await?;
    sqlx::query("DELETE FROM tenants WHERE id != 0")
        .execute(pool)
        .await?;

    let actor = UserId::nil();

    // ============================================================
    // Tenant A
    // ============================================================
    let ta = DbTenant::insert(
        pool,
        DbTenant {
            id: 0,
            subdomain: "alpha".into(),
            name: "Alpha Corp".into(),
            owner_id: None,
            is_deleted: false,
            created_at: Utc::now(),
            updated_at: None,
        },
    )
    .await?;
    let ta = TenantId::new(ta as u32);
    tracing::info!("✅ tenant A = {}", ta);

    // Роли тенанта A: admin (много прав), viewer (только чтение), editor (чтение+запись).
    let role_a_admin = DbRole::insert(
        pool,
        DbRole {
            tenant_id: ta.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: "admin".into(),
            description: Some("Full access".into()),
            perms: mask_to_bytes(0b1111),
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    let role_a_viewer = DbRole::insert(
        pool,
        DbRole {
            tenant_id: ta.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: "viewer".into(),
            description: Some("Read only".into()),
            perms: mask_to_bytes(0b0001),
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    let role_a_editor = DbRole::insert(
        pool,
        DbRole {
            tenant_id: ta.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: "editor".into(),
            description: Some("Read+write".into()),
            perms: mask_to_bytes(0b0011),
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!(
        "✅ tenant A roles: admin={}, viewer={}, editor={}",
        role_a_admin,
        role_a_viewer,
        role_a_editor
    );

    // Юзер A
    let user_a = DbUser::insert(
        pool,
        DbUser {
            tenant_id: ta.as_u32() as i64,
            id: uuid::Uuid::nil(),
            username: "alice".into(),
            emails: vec!["alice@alpha.local".into()],
            region: Region::Europe as i16,
            trust_level: TrustLevel::User as i16,
            flags: Flags::EMAIL_VERIFIED.0 as i32,
            is_active: true,
            is_deleted: false,
            pwd_hash: None,
            pwd_salt: None,
            created_at: Utc::now(),
            updated_at: None,
            deleted_at: None,
            deleted_by: None,
        },
    )
    .await?;
    let user_a = UserId::from_uuid(user_a);
    tracing::info!("✅ tenant A user = {}", user_a);

    // ============================================================
    // Tenant B
    // ============================================================
    let tb = DbTenant::insert(
        pool,
        DbTenant {
            id: 0,
            subdomain: "beta".into(),
            name: "Beta Corp".into(),
            owner_id: None,
            is_deleted: false,
            created_at: Utc::now(),
            updated_at: None,
        },
    )
    .await?;
    let tb = TenantId::new(tb as u32);
    tracing::info!("✅ tenant B = {}", tb);

    // Роли тенанта B: admin (другие права!), manager, support.
    // Специально даём admin другие perms, чтобы видеть, что роль A.admin
    // не «просачивается» в B по title.
    let role_b_admin = DbRole::insert(
        pool,
        DbRole {
            tenant_id: tb.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: "admin".into(), // тот же title, что у A!
            description: Some("Beta admin".into()),
            perms: mask_to_bytes(0b1110), // другие биты
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    let role_b_manager = DbRole::insert(
        pool,
        DbRole {
            tenant_id: tb.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: "manager".into(),
            description: Some("Manager".into()),
            perms: mask_to_bytes(0b0100),
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!(
        "✅ tenant B roles: admin={}, manager={}",
        role_b_admin,
        role_b_manager
    );

    // Юзер B
    let user_b = DbUser::insert(
        pool,
        DbUser {
            tenant_id: tb.as_u32() as i64,
            id: uuid::Uuid::nil(),
            username: "bob".into(),
            emails: vec!["bob@beta.local".into()],
            region: Region::Usa as i16,
            trust_level: TrustLevel::User as i16,
            flags: Flags::EMAIL_VERIFIED.0 as i32,
            is_active: true,
            is_deleted: false,
            pwd_hash: None,
            pwd_salt: None,
            created_at: Utc::now(),
            updated_at: None,
            deleted_at: None,
            deleted_by: None,
        },
    )
    .await?;
    let user_b = UserId::from_uuid(user_b);
    tracing::info!("✅ tenant B user = {}", user_b);

    // ============================================================
    // Привязка ролей
    // ============================================================
    // alice: viewer + editor (в A)
    // bob:   admin (в B)
    for role_id in [role_a_viewer, role_a_editor] {
        DbUserRole::insert(
            pool,
            DbUserRole {
                tenant_id: ta.as_u32() as i64,
                user_id: user_a.as_uuid(),
                role_id,
                created_at: Utc::now(),
                created_by: actor.as_uuid(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await?;
    }
    DbUserRole::insert(
        pool,
        DbUserRole {
            tenant_id: tb.as_u32() as i64,
            user_id: user_b.as_uuid(),
            role_id: role_b_admin,
            created_at: Utc::now(),
            created_by: actor.as_uuid(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;

    // ============================================================
    // Проверка: perms
    // ============================================================
    let a_before = user_perms(pool, ta, user_a).await?;
    let b_before = user_perms(pool, tb, user_b).await?;
    tracing::info!("── perms BEFORE ──");
    tracing::info!("  alice (A: viewer|editor):  {}", bits(a_before));
    tracing::info!("  bob   (B: admin):          {}", bits(b_before));

    // Ожидание:
    //   alice: viewer(0b0001) | editor(0b0011) = 0b0011
    //   bob:   admin B(0b1110)                = 0b1110
    assert_eq!(a_before.to_bits() & 0xFF, 0b0011, "alice perms mismatch");
    assert_eq!(b_before.to_bits() & 0xFF, 0b1110, "bob perms mismatch");

    // ============================================================
    // Убираем роль у alice: editor → остаётся только viewer
    // ============================================================
    DbUserRole::delete_by_pk(pool, ta.as_u32() as i64, user_a.as_uuid(), role_a_editor).await?;
    let a_after = user_perms(pool, ta, user_a).await?;
    tracing::info!("── perms AFTER remove editor from alice ──");
    tracing::info!("  alice: {}", bits(a_after));
    assert_eq!(
        a_after.to_bits() & 0xFF,
        0b0001,
        "alice after perms mismatch"
    );

    // ============================================================
    // Изоляция тенантов: роли A.admin не видны в B
    // ============================================================
    // admin у A и B — разные записи (разные id), у них один title.
    assert_ne!(
        role_a_admin, role_b_admin,
        "different role ids for same title"
    );
    let a_admins = DbRole::find_all_in_scope(pool, ta.as_u32() as i64).await?;
    let b_admins = DbRole::find_all_in_scope(pool, tb.as_u32() as i64).await?;
    assert_eq!(a_admins.len(), 3, "A must have 3 roles");
    assert_eq!(b_admins.len(), 2, "B must have 2 roles");
    assert!(
        a_admins.iter().all(|r| r.tenant_id == ta.as_u32() as i64),
        "A roles leak"
    );
    assert!(
        b_admins.iter().all(|r| r.tenant_id == tb.as_u32() as i64),
        "B roles leak"
    );

    // user_perms по тенанту A для user_b не должно ничего найти
    // (даже если бы id совпал — но они разные).
    let cross = user_perms(pool, ta, user_b).await?;
    tracing::info!("── cross-tenant check ──");
    tracing::info!("  perms(A, bob) = {}", bits(cross));
    assert_eq!(cross.to_bits(), 0, "cross-tenant leak!");

    tracing::info!("════════ DEMO OK ════════");
    Ok(())
}

/// Упаковывает младшие 128 бит маски в `[u8; 16]` LE (для вставки в BYTEA).
fn mask_to_bytes(v: u128) -> [u8; 16] {
    v.to_le_bytes()
}

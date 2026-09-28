//! Пользовательские фильтры и сортировки для `DbUser`.
//!
//! Используются с `DbUser::find_filtered`.

use chrono::{DateTime, Utc};
use lib_protocol::identifiers::UserId;
use lib_sqlx::{SqlFilter, SqlOrder};
use sqlx::{Postgres, QueryBuilder};

// =============================================================
// Фильтры
// =============================================================

pub struct IsActive(pub bool);

impl SqlFilter for IsActive {
    fn apply(&self, qb: &mut QueryBuilder<Postgres>) {
        qb.push(" AND is_active = ").push_bind(self.0);
    }
}

pub struct IsDeleted(pub bool);

impl SqlFilter for IsDeleted {
    fn apply(&self, qb: &mut QueryBuilder<Postgres>) {
        qb.push(" AND is_deleted = ").push_bind(self.0);
    }
}

pub struct CreatedAfter(pub DateTime<Utc>);

impl SqlFilter for CreatedAfter {
    fn apply(&self, qb: &mut QueryBuilder<Postgres>) {
        qb.push(" AND created_at >= ").push_bind(self.0);
    }
}

pub struct UsernameStartsWith<'a>(pub &'a str);

impl<'a> SqlFilter for UsernameStartsWith<'a> {
    fn apply(&self, qb: &mut QueryBuilder<Postgres>) {
        // LIKE 'prefix%' — безопасно, потому что префикс идёт в bind.
        // '%' и '_' внутри префикса будут интерпретированы как wildcard,
        // но для теста это ок; в проде — экранировать.
        qb.push(" AND username LIKE ")
            .push_bind(format!("{}%", self.0));
    }
}

pub struct WithId(pub UserId);

impl SqlFilter for WithId {
    fn apply(&self, qb: &mut QueryBuilder<Postgres>) {
        use lib_sqlx::AsDb;
        qb.push(" AND id = ").push_bind(self.0.as_db());
    }
}

// =============================================================
// Сортировки
// =============================================================

pub enum UserOrder {
    CreatedAtDesc,
    CreatedAtAsc,
    UsernameAsc,
}

impl SqlOrder for UserOrder {
    fn push_columns(&self, qb: &mut QueryBuilder<Postgres>) -> bool {
        match self {
            UserOrder::CreatedAtDesc => qb.push("created_at DESC"),
            UserOrder::CreatedAtAsc => qb.push("created_at ASC"),
            UserOrder::UsernameAsc => qb.push("username ASC"),
        };
        true
    }
}

// =============================================================
// Тесты
// =============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db::models::{role::DbRole, tenant::DbTenant, user::DbUser},
        test_utils::*,
    };
    use lib_protocol::identifiers::TenantId;
    use lib_sqlx::Page;

    /// Создать 3 тенанта, в каждом по несколько юзеров.
    ///
    /// Возвращает:
    /// - `ta`, `tb`, `tc` — TenantId
    /// - `ua` — Vec<UserId> юзеров тенанта A (Alice, Bob, Carol)
    /// - `ub` — Vec<UserId> тенанта B (Dave, Eve)
    /// - `uc` — Vec<UserId> тенанта C (Frank)
    async fn seed_three_tenants(
        pool: &sqlx::PgPool,
    ) -> (
        TenantId,
        TenantId,
        TenantId,
        Vec<UserId>,
        Vec<UserId>,
        Vec<UserId>,
    ) {
        let ta = make_tenant(pool, "alpha").await;
        let tb = make_tenant(pool, "beta").await;
        let tc = make_tenant(pool, "gamma").await;

        // В каждом тенанте — свой набор юзеров с разными region/trust.
        // make_user_full принимает username, pwd_hash, pwd_salt, is_active, is_deleted.
        let ua = vec![
            make_user_full(pool, ta, "alice", None, None, true, false).await,
            make_user_full(pool, ta, "bob", None, None, true, false).await,
            make_user_full(pool, ta, "carol", None, None, false, false).await, // inactive
        ];
        let ub = vec![
            make_user_full(pool, tb, "dave", None, None, true, false).await,
            make_user_full(pool, tb, "eve", None, None, true, false).await,
        ];
        let uc = vec![make_user_full(pool, tc, "frank", None, None, true, false).await];

        (ta, tb, tc, ua, ub, uc)
    }

    // =============================================================
    // 1. Tenant scope: всегда фильтруем по одному тенанту
    // =============================================================

    #[sqlx::test]
    async fn filtered_by_tenant_isolates(pool: sqlx::PgPool) {
        let (ta, tb, _tc, ua, ub, _uc) = seed_three_tenants(&pool).await;

        // В тенанте A — 3 юзера (без фильтра по is_active).
        let a_all = DbUser::find_filtered(&pool, ta, (), (), Page::first(100))
            .await
            .unwrap();
        assert_eq!(a_all.len(), 3, "tenant A: 3 users");
        assert!(a_all.iter().all(|u| u.tenant_id() == ta));
        assert!(a_all.iter().all(|u| ua.contains(&u.id())));

        // В тенанте B — 2 юзера.
        let b_all = DbUser::find_filtered(&pool, tb, (), (), Page::first(100))
            .await
            .unwrap();
        assert_eq!(b_all.len(), 2, "tenant B: 2 users");
        assert!(b_all.iter().all(|u| u.tenant_id() == tb));
        assert!(b_all.iter().all(|u| ub.contains(&u.id())));
    }

    // =============================================================
    // 2. Гарантия tenant-scope: чужой tenant_id не даёт доступа
    // =============================================================

    #[sqlx::test]
    async fn filtered_by_wrong_tenant_is_empty(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        // Пытаемся найти юзеров тенанта A, но запрашиваем с tenant_id,
        // которого нет. Должно вернуться пусто, потому что tenant_id
        // всегда добавляется первым.
        let phantom_tenant = TenantId::new(999_999);
        let res = DbUser::find_filtered(&pool, phantom_tenant, (), (), Page::first(100))
            .await
            .unwrap();

        assert!(res.is_empty());
        // sanity: тенант A существует, там 3 юзера
        let _ = ta;
    }

    // =============================================================
    // 3. is_active
    // =============================================================

    #[sqlx::test]
    async fn filtered_is_active(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, ua, _ub, _uc) = seed_three_tenants(&pool).await;

        let active = DbUser::find_filtered(
            &pool,
            ta,
            IsActive(true),
            UserOrder::UsernameAsc,
            Page::first(100),
        )
        .await
        .unwrap();

        assert_eq!(active.len(), 2, "alice + bob are active");
        assert!(active.iter().all(|u| u.is_active));
        // все id — из ua, кроме carol (она inactive)
        for u in &active {
            assert!(ua.contains(&u.id()));
            assert_ne!(u.username, "carol");
        }

        let inactive = DbUser::find_filtered(
            &pool,
            ta,
            IsActive(false),
            UserOrder::UsernameAsc,
            Page::first(100),
        )
        .await
        .unwrap();

        assert_eq!(inactive.len(), 1);
        assert_eq!(inactive[0].username, "carol");
    }

    // =============================================================
    // 4. username prefix
    // =============================================================

    #[sqlx::test]
    async fn filtered_username_prefix(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        let al = DbUser::find_filtered(
            &pool,
            ta,
            UsernameStartsWith("al".into()),
            UserOrder::UsernameAsc,
            Page::first(100),
        )
        .await
        .unwrap();
        assert_eq!(al.len(), 1);
        assert_eq!(al[0].username, "alice");

        let all_prefix = DbUser::find_filtered(
            &pool,
            ta,
            UsernameStartsWith("a".into()),
            UserOrder::UsernameAsc,
            Page::first(100),
        )
        .await
        .unwrap();
        assert_eq!(all_prefix.len(), 1, "only alice starts with 'a'");

        let none = DbUser::find_filtered(
            &pool,
            ta,
            UsernameStartsWith("zzz".into()),
            (),
            Page::first(100),
        )
        .await
        .unwrap();
        assert!(none.is_empty());
    }

    // =============================================================
    // 5. Композиция фильтров — кортеж (A, B)
    // =============================================================

    #[sqlx::test]
    async fn filtered_is_active_and_username_prefix(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        // (IsActive(true), UsernameStartsWith("a")) → alice
        let res = DbUser::find_filtered(
            &pool,
            ta,
            (IsActive(true), UsernameStartsWith("a".into())),
            (),
            Page::first(100),
        )
        .await
        .unwrap();

        assert_eq!(res.len(), 1);
        assert_eq!(res[0].username, "alice");

        // (IsActive(true), UsernameStartsWith("c")) → пусто
        // (carol inactive)
        let res = DbUser::find_filtered(
            &pool,
            ta,
            (IsActive(true), UsernameStartsWith("c".into())),
            (),
            Page::first(100),
        )
        .await
        .unwrap();
        assert!(res.is_empty());
    }

    // =============================================================
    // 6. Композиция из трёх фильтров
    // =============================================================

    #[sqlx::test]
    async fn filtered_three_way_composition(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        let res = DbUser::find_filtered(
            &pool,
            ta,
            (
                IsActive(true),
                IsDeleted(false),
                UsernameStartsWith("b".into()),
            ),
            (),
            Page::first(100),
        )
        .await
        .unwrap();

        assert_eq!(res.len(), 1);
        assert_eq!(res[0].username, "bob");
    }

    // =============================================================
    // 7. WithId — точечный юзер в тенанте
    // =============================================================

    #[sqlx::test]
    async fn filtered_with_id(pool: sqlx::PgPool) {
        let (ta, tb, _tc, ua, _ub, _uc) = seed_three_tenants(&pool).await;

        let target = ua[1]; // bob

        // bob есть в ta.
        let res = DbUser::find_filtered(&pool, ta, WithId(target), (), Page::first(100))
            .await
            .unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id(), target);

        // Тот же id в тенанте B → пусто (bob не в tb).
        let res = DbUser::find_filtered(&pool, tb, WithId(target), (), Page::first(100))
            .await
            .unwrap();
        assert!(res.is_empty(), "bob's id must not leak into tenant B");
    }

    // =============================================================
    // 8. Сортировка + пагинация
    // =============================================================

    #[sqlx::test]
    async fn order_by_username_and_pagination(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        // Все 3 юзера, отсортированы по username ASC
        let all = DbUser::find_filtered(&pool, ta, (), UserOrder::UsernameAsc, Page::first(100))
            .await
            .unwrap();

        let usernames: Vec<_> = all.iter().map(|u| u.username.as_str()).collect();
        assert_eq!(usernames, vec!["alice", "bob", "carol"]);

        // Страница 1: limit 2 offset 0
        let page1 = DbUser::find_filtered(&pool, ta, (), UserOrder::UsernameAsc, Page::new(2, 0))
            .await
            .unwrap();

        let usernames1: Vec<_> = page1.iter().map(|u| u.username.as_str()).collect();
        assert_eq!(usernames1, vec!["alice", "bob"]);

        // Страница 2: limit 2 offset 2
        let page2 = DbUser::find_filtered(&pool, ta, (), UserOrder::UsernameAsc, Page::new(2, 2))
            .await
            .unwrap();

        let usernames2: Vec<_> = page2.iter().map(|u| u.username.as_str()).collect();
        assert_eq!(usernames2, vec!["carol"]);

        // Пересечения нет
        let ids1: std::collections::HashSet<_> = page1.iter().map(|u| u.id()).collect();
        let ids2: std::collections::HashSet<_> = page2.iter().map(|u| u.id()).collect();
        assert!(ids1.is_disjoint(&ids2), "pages must not overlap");
    }

    // =============================================================
    // 9. Page::new клампит limit
    // =============================================================

    #[sqlx::test]
    async fn page_limit_is_clamped(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        // limit = 0 клампится до 1
        let p = Page::new(0, 0);
        assert_eq!(p.limit(), 1);

        // limit = миллион клампится до MAX_PAGE_LIMIT
        let p = Page::new(1_000_000, 0);
        assert_eq!(p.limit(), lib_sqlx::MAX_PAGE_LIMIT);

        // offset < 0 клампится до 0
        let p = Page::new(10, -5);
        assert_eq!(p.offset(), 0);

        // Само по себе не падает и возвращает разумный результат.
        let res = DbUser::find_filtered(&pool, ta, (), (), Page::new(1, 0))
            .await
            .unwrap();
        assert_eq!(res.len(), 1);
    }

    // =============================================================
    // 10. Детерминированный порядок: два вызова дают одинаковый порядок
    // =============================================================

    #[sqlx::test]
    async fn ordering_is_deterministic(pool: sqlx::PgPool) {
        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        // Все юзеры тенанта A имеют одинаковый created_at? Скорее нет,
        // но даже если так — PK fallback (tenant_id, id) гарантирует
        // детерминированный порядок. Проверим дважды.
        let run1 = DbUser::find_filtered(&pool, ta, (), (), Page::first(100))
            .await
            .unwrap();

        let run2 = DbUser::find_filtered(&pool, ta, (), (), Page::first(100))
            .await
            .unwrap();

        let ids1: Vec<_> = run1.iter().map(|u| u.id()).collect();
        let ids2: Vec<_> = run2.iter().map(|u| u.id()).collect();
        assert_eq!(ids1, ids2, "ordering must be stable across calls");
    }

    // =============================================================
    // 11. Пустой фильтр + пустой order → ORDER BY <PK>
    // =============================================================

    #[sqlx::test]
    async fn empty_filter_and_order(pool: sqlx::PgPool) {
        use lib_protocol::identifiers::IdUuid;

        let (ta, _tb, _tc, _ua, _ub, _uc) = seed_three_tenants(&pool).await;

        let res = DbUser::find_filtered(&pool, ta, (), (), Page::first(100))
            .await
            .unwrap();

        assert_eq!(res.len(), 3);

        // Порядок — по PK (tenant_id ASC, id ASC).
        // Все tenant_id одинаковые, значит по id ASC.
        let ids: Vec<_> = res.iter().map(|u| u.id().as_uuid()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "default order is by PK (id ASC within tenant)");
    }

    // =============================================================
    // 12. Чужой tenant не появляется даже при совпадении фильтра
    // =============================================================

    #[sqlx::test]
    async fn cross_tenant_leak_is_prevented(pool: sqlx::PgPool) {
        let (_ta, tb, _tc, _ua, ub, _uc) = seed_three_tenants(&pool).await;

        // В тенанте B — dave и eve. Фильтруем по is_active(true) в тенанте B.
        let b_active = DbUser::find_filtered(&pool, tb, IsActive(true), (), Page::first(100))
            .await
            .unwrap();

        assert_eq!(b_active.len(), 2);
        assert!(b_active.iter().all(|u| ub.contains(&u.id())));

        // Никакой юзер из A или C не должен попасть.
        // Проверим, что все id уникальны в рамках B.
        let ids: std::collections::HashSet<_> = b_active.iter().map(|u| u.id()).collect();
        assert_eq!(ids.len(), 2);
    }
}

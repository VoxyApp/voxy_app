// Also check normal (non-test) targets, so feature-matrix checks compile dependencies.
pub use lib_sqlx::AsDb;
pub use sqlx::Database;

#[cfg(feature = "postgres")]
const _: fn() = || {
    fn accepts_default_filter<T: lib_sqlx::SqlFilter>() {}
    accepts_default_filter::<()>();
};

#[cfg(test)]
mod tests {
    use lib_sqlx::{Page, Repo, SqlFilter, sqlx};

    #[derive(Debug, Clone, Copy)]
    struct Tenant(i64);
    impl lib_sqlx::AsDb<i64> for Tenant {
        fn as_db(self) -> i64 {
            self.0
        }
    }
    impl lib_sqlx::FromDb<i64> for Tenant {
        fn from_db(value: i64) -> Self {
            Self(value)
        }
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("items")]
    #[pk(tenant_id, id)]
    #[repo(backend = "sqlite")]
    struct Item {
        #[db_type(Tenant)]
        tenant_id: i64,
        id: i64,
        #[unique]
        name: String,
        #[index]
        value: i64,
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("generated")]
    #[pk(id)]
    #[repo(backend = "sqlite")]
    struct Generated {
        #[repo(returning)]
        #[sqlx_type("i64")]
        id: i64,
        name: String,
    }

    #[derive(Debug, PartialEq)]
    struct Domain {
        name: String,
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("items")]
    #[pk(tenant_id, id)]
    #[repo(backend = "sqlite", domain(Domain), partial)]
    struct Projection {
        #[db_type(Tenant)]
        tenant_id: i64,
        id: i64,
        #[domain]
        #[unique]
        name: String,
        #[index]
        value: i64,
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("multi")]
    #[pk(id)]
    #[repo(backend = "sqlite")]
    struct Multi {
        #[repo(returning)]
        #[sqlx_type("i64")]
        id: i64,
        #[repo(returning)]
        #[sqlx_type("i64")]
        revision: i64,
        name: String,
    }

    struct Value(i64);
    impl SqlFilter<sqlx::Sqlite> for Value {
        fn apply(&self, qb: &mut sqlx::QueryBuilder<sqlx::Sqlite>) {
            qb.push(" AND value = ").push_bind(self.0);
        }
    }

    #[tokio::test]
    async fn repositories_support_pools_connections_transactions_and_scopes() -> sqlx::Result<()> {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await?;
        sqlx::raw_sql(include_str!("../schema.sql"))
            .execute(&pool)
            .await?;
        Item::insert(
            &pool,
            NewItem {
                tenant_id: Tenant(1),
                id: 7,
                name: "same",
                value: 10,
            },
        )
        .await?;
        let mut connection = pool.acquire().await?;
        Item::insert(
            &mut *connection,
            NewItem {
                tenant_id: Tenant(2),
                id: 7,
                name: "same",
                value: 20,
            },
        )
        .await?;
        assert_eq!(
            Item::find_by_pk(&mut *connection, Tenant(1), 7)
                .await?
                .map(|r| r.value),
            Some(10)
        );
        drop(connection);
        let mut tx = pool.begin().await?;
        assert!(
            Item::update(
                &mut *tx,
                UpdateItem {
                    tenant_id: Tenant(1),
                    id: 7,
                    name: "changed",
                    value: 11
                }
            )
            .await?
        );
        assert_eq!(
            Item::find_by_pk(&mut *tx, Tenant(1), 7)
                .await?
                .map(|r| r.value),
            Some(11)
        );
        tx.rollback().await?;
        assert_eq!(
            Item::find_by_pk(&pool, Tenant(1), 7)
                .await?
                .map(|r| r.value),
            Some(10)
        );
        let mut tx = pool.begin().await?;
        assert!(
            Item::update(
                &mut *tx,
                UpdateItem {
                    tenant_id: Tenant(1),
                    id: 7,
                    name: "changed",
                    value: 11
                }
            )
            .await?
        );
        assert_eq!(
            Item::find_filtered(&mut *tx, Tenant(1), (Value(11), ()), (), Page::first(10))
                .await?
                .len(),
            1
        );
        tx.commit().await?;
        assert_eq!(
            Item::find_by_name(&pool, Tenant(2), "same")
                .await?
                .map(|r| r.value),
            Some(20)
        );
        assert!(
            Item::find_by_name(&pool, Tenant(2), "changed")
                .await?
                .is_none()
        );
        assert_eq!(
            Item::find_all_by_value(&pool, Tenant(1), 20).await?.len(),
            0
        );
        let scoped = Item::find_all_in_scope(&pool, Tenant(2)).await?;
        assert_eq!(scoped.len(), 1);
        assert_eq!(
            (scoped[0].tenant_id, scoped[0].id, scoped[0].name.as_str()),
            (2, 7, "same")
        );
        assert_eq!(Item::count_in_scope(&pool, Tenant(2)).await?, 1);
        assert!(Item::exists_by_pk(&pool, Tenant(2), 7).await?);
        assert!(!Item::delete_by_pk(&pool, Tenant(3), 7).await?);
        let mut tx = pool.begin().await?;
        assert!(Item::delete_by_pk(&mut *tx, Tenant(1), 7).await?);
        tx.rollback().await?;
        assert!(Item::exists_by_pk(&pool, Tenant(1), 7).await?);
        assert!(Item::delete_by_pk(&pool, Tenant(1), 7).await?);
        assert!(Item::exists_by_pk(&pool, Tenant(2), 7).await?);
        assert_eq!(Item::find_all(&pool).await?.len(), 1);
        assert_eq!(
            Projection::find_by_pk(&pool, Tenant(2), 7).await?,
            Some(Domain {
                name: "same".into()
            })
        );
        let raw = Projection::find_by_pk_raw(&pool, Tenant(2), 7)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        assert_eq!(
            (raw.tenant_id, raw.id, raw.value, raw.name.as_str()),
            (2, 7, 20, "same")
        );
        assert_eq!(Projection::find_all_raw(&pool).await?.len(), 1);
        assert_eq!(
            Projection::find_all_in_scope_raw(&pool, Tenant(1))
                .await?
                .len(),
            0
        );
        assert_eq!(
            Projection::find_by_name_raw(&pool, Tenant(2), "same")
                .await?
                .map(|r| r.id),
            Some(7)
        );
        assert_eq!(
            Projection::find_all_by_value_raw(&pool, Tenant(2), 20)
                .await?
                .len(),
            1
        );
        assert_eq!(
            Projection::find_filtered_raw(&pool, Tenant(1), (), (), Page::first(10))
                .await?
                .len(),
            0
        );
        let (multi_id, revision) = Multi::insert(&pool, NewMulti { name: "multi" }).await?;
        let multi = Multi::find_by_pk(&pool, multi_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        assert_eq!(
            (multi.id, multi.revision, multi.name.as_str()),
            (multi_id, revision, "multi")
        );
        let id = Generated::insert(&pool, NewGenerated { name: "generated" }).await?;
        let generated = Generated::find_by_pk(&pool, id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        assert_eq!((generated.id, generated.name.as_str()), (id, "generated"));
        Ok(())
    }
}

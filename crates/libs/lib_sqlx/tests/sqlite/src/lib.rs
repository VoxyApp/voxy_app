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
    #[repo(backend = "sqlite", scoped)]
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
    #[repo(backend = "sqlite", domain(Domain), partial, scoped)]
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
    #[tokio::test]
    async fn bound_scope_rejects_spoofing_and_reborrows_transactions() -> sqlx::Result<()> {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await?;
        sqlx::raw_sql(include_str!("../schema.sql"))
            .execute(&pool)
            .await?;
        let mut one = Item::scoped(&pool, Tenant(1));
        let mut two = Item::scoped(&pool, Tenant(2));
        one.reborrow()
            .insert(NewItem {
                tenant_id: Tenant(1),
                id: 7,
                name: "same",
                value: 10,
            })
            .await?;
        two.reborrow()
            .insert(NewItem {
                tenant_id: Tenant(2),
                id: 7,
                name: "same",
                value: 20,
            })
            .await?;
        assert_eq!(
            one.reborrow().find_by_pk(7).await?.map(|r| r.value),
            Some(10)
        );
        assert_eq!(
            two.reborrow().find_by_name("same").await?.map(|r| r.value),
            Some(20)
        );
        assert!(one.reborrow().find_all_by_value(20).await?.is_empty());
        assert_eq!(one.reborrow().count_in_scope().await?, 1);
        assert_eq!(two.reborrow().find_all_in_scope().await?.len(), 1);
        assert!(one.reborrow().exists_by_pk(7).await?);
        assert!(matches!(
            one.reborrow()
                .insert(NewItem {
                    tenant_id: Tenant(2),
                    id: 8,
                    name: "spoof",
                    value: 99
                })
                .await,
            Err(sqlx::Error::InvalidArgument(_))
        ));
        assert!(matches!(
            one.reborrow()
                .update(UpdateItem {
                    tenant_id: Tenant(2),
                    id: 7,
                    name: "spoof",
                    value: 99
                })
                .await,
            Err(sqlx::Error::InvalidArgument(_))
        ));
        assert_eq!(
            two.reborrow().find_by_pk(7).await?.map(|r| r.value),
            Some(20)
        );
        assert!(!two.reborrow().exists_by_pk(8).await?);
        assert!(!Item::scoped(&pool, Tenant(3)).delete_by_pk(7).await?);
        let mut tx = pool.begin().await?;
        {
            let mut bound = Item::scoped(&mut *tx, Tenant(1));
            assert!(
                bound
                    .reborrow()
                    .update(UpdateItem {
                        tenant_id: Tenant(1),
                        id: 7,
                        name: "changed",
                        value: 11
                    })
                    .await?
            );
            assert_eq!(
                bound.reborrow().find_by_pk(7).await?.map(|r| r.value),
                Some(11)
            );
            bound
                .reborrow()
                .insert(NewItem {
                    tenant_id: Tenant(1),
                    id: 8,
                    name: "temporary",
                    value: 30,
                })
                .await?;
            assert_eq!(bound.reborrow().count_in_scope().await?, 2);
            assert!(bound.reborrow().delete_by_pk(7).await?);
            assert!(!bound.reborrow().exists_by_pk(7).await?);
        }
        tx.rollback().await?;
        assert_eq!(
            one.reborrow().find_by_pk(7).await?.map(|r| r.value),
            Some(10)
        );
        assert!(!one.reborrow().exists_by_pk(8).await?);
        let mut connection = pool.acquire().await?;
        {
            let mut bound = Item::scoped(&mut *connection, Tenant(2));
            assert_eq!(bound.reborrow().count_in_scope().await?, 1);
            assert!(bound.reborrow().delete_by_pk(7).await?);
            assert_eq!(bound.reborrow().count_in_scope().await?, 0);
        }
        drop(connection);
        assert_eq!(one.reborrow().count_in_scope().await?, 1);
        assert_eq!(
            Projection::scoped(&pool, Tenant(1)).find_by_pk(7).await?,
            Some(Domain {
                name: "same".into()
            })
        );
        Ok(())
    }
    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("text_scopes")]
    #[pk(tenant_id, id)]
    #[repo(backend = "sqlite", scoped)]
    struct TextScope {
        tenant_id: String,
        id: i64,
        name: String,
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("optional_scopes")]
    #[pk(tenant_id, id)]
    #[repo(backend = "sqlite", scoped)]
    struct OptionalScope {
        tenant_id: Option<String>,
        id: i64,
        name: String,
    }

    #[derive(Debug, Clone, sqlx::FromRow, Repo)]
    #[table("blob_scopes")]
    #[pk(tenant_id, id)]
    #[repo(backend = "sqlite", scoped)]
    struct BlobScope {
        tenant_id: Vec<u8>,
        id: i64,
        name: String,
    }

    #[tokio::test]
    async fn scope_guards_preserve_borrowed_and_owned_database_values() -> sqlx::Result<()> {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await?;
        sqlx::raw_sql(include_str!("../schema.sql"))
            .execute(&pool)
            .await?;

        {
            let mut bound = TextScope::scoped(&pool, "one");
            bound
                .reborrow()
                .insert(NewTextScope {
                    tenant_id: "one",
                    id: 7,
                    name: "original",
                })
                .await?;
            assert!(
                bound
                    .reborrow()
                    .update(UpdateTextScope {
                        tenant_id: "one",
                        id: 7,
                        name: "changed"
                    })
                    .await?
            );
            assert_eq!(
                bound.reborrow().find_by_pk(7).await?.map(|row| {
                    assert_eq!(row.id, 7);
                    assert_eq!(row.tenant_id, "one");
                    row.name
                }),
                Some("changed".into())
            );
            assert!(matches!(
                bound
                    .reborrow()
                    .insert(NewTextScope {
                        tenant_id: "two",
                        id: 8,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert!(matches!(
                bound
                    .reborrow()
                    .update(UpdateTextScope {
                        tenant_id: "two",
                        id: 7,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert_eq!(bound.reborrow().count_in_scope().await?, 1);
            assert_eq!(TextScope::scoped(&pool, "two").count_in_scope().await?, 0);
        }

        {
            let mut bound = OptionalScope::scoped(&pool, Some("one"));
            bound
                .reborrow()
                .insert(NewOptionalScope {
                    tenant_id: Some("one"),
                    id: 7,
                    name: "original",
                })
                .await?;
            assert!(
                bound
                    .reborrow()
                    .update(UpdateOptionalScope {
                        tenant_id: Some("one"),
                        id: 7,
                        name: "changed"
                    })
                    .await?
            );
            assert_eq!(
                bound.reborrow().find_by_pk(7).await?.map(|row| {
                    assert_eq!(row.id, 7);
                    assert_eq!(row.tenant_id.as_deref(), Some("one"));
                    row.name
                }),
                Some("changed".into())
            );
            assert!(matches!(
                bound
                    .reborrow()
                    .insert(NewOptionalScope {
                        tenant_id: Some("two"),
                        id: 8,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert!(matches!(
                bound
                    .reborrow()
                    .update(UpdateOptionalScope {
                        tenant_id: Some("two"),
                        id: 7,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert_eq!(bound.reborrow().count_in_scope().await?, 1);
            assert_eq!(
                OptionalScope::scoped(&pool, Some("two"))
                    .count_in_scope()
                    .await?,
                0
            );
        }

        {
            let mut bound = BlobScope::scoped(&pool, b"one".as_slice());
            bound
                .reborrow()
                .insert(NewBlobScope {
                    tenant_id: b"one".as_slice(),
                    id: 7,
                    name: "original",
                })
                .await?;
            assert!(
                bound
                    .reborrow()
                    .update(UpdateBlobScope {
                        tenant_id: b"one".as_slice(),
                        id: 7,
                        name: "changed"
                    })
                    .await?
            );
            assert_eq!(
                bound.reborrow().find_by_pk(7).await?.map(|row| {
                    assert_eq!(row.id, 7);
                    assert_eq!(row.tenant_id.as_slice(), b"one");
                    row.name
                }),
                Some("changed".into())
            );
            assert!(matches!(
                bound
                    .reborrow()
                    .insert(NewBlobScope {
                        tenant_id: b"two".as_slice(),
                        id: 8,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert!(matches!(
                bound
                    .reborrow()
                    .update(UpdateBlobScope {
                        tenant_id: b"two".as_slice(),
                        id: 7,
                        name: "spoof"
                    })
                    .await,
                Err(sqlx::Error::InvalidArgument(_))
            ));
            assert_eq!(bound.reborrow().count_in_scope().await?, 1);
            assert_eq!(
                BlobScope::scoped(&pool, b"two".as_slice())
                    .count_in_scope()
                    .await?,
                0
            );
        }

        assert!(matches!(
            OptionalScope::scoped(&pool, None)
                .insert(NewOptionalScope {
                    tenant_id: Some("one"),
                    id: 9,
                    name: "spoof"
                })
                .await,
            Err(sqlx::Error::InvalidArgument(_))
        ));
        Ok(())
    }
}

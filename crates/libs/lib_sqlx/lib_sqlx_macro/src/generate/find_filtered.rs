//! `find_filtered<F, O>` — динамический поиск через `QueryBuilder`.
//!
//! Включается только при `feature = "filter"`.
//!
//! ## Гарантии
//!
//! - Генерируется только для структур, где первая часть PK — это
//!   `tenant_id` с `#[db_type(TenantId)]`. Для остальных структур
//!   (например `DbTenant` с PK `id`) метод не генерируется.
//! - `WHERE` всегда содержит `AND tenant_id = $1`. Даже если `filter`
//!   его не задаёт — параметр `tenant_id` обязателен на уровне сигнатуры.
//! - `ORDER BY` всегда заканчивается **всеми** компонентами PK в порядке
//!   `#[pk(...)]`. Это гарантирует детерминированный порядок для
//!   `LIMIT`/`OFFSET`.
//!
//! ## Что теряется
//!
//! - Нет проверки SQL на этапе компиляции — `QueryBuilder` runtime.
//! - `find_filtered` **не должен** использоваться в горячем пути.
//!   Для горячего пути есть `find_by_pk` / `find_all` / `find_all_in_scope`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
) -> Result<TokenStream> {
    // Первая часть PK должна быть tenant_id с #[db_type(TenantId)].
    // Иначе не генерируем — семантика find_filtered не подходит
    // (например, DbTenant с PK id: «фильтровать тенанты внутри тенанта»).
    let Some(&first_pk_idx) = pk_indices.first() else {
        return Ok(quote! {});
    };
    let first = &fields[first_pk_idx];

    let is_tenant_scope = first.column_name == "tenant_id"
        && first
            .db_type
            .as_ref()
            .and_then(|p| p.segments.last())
            .map(|s| s.ident == "TenantId")
            .unwrap_or(false);

    if !is_tenant_scope {
        return Ok(quote! {});
    }

    let scope_name = &first.rust_name; // `tenant_id`
    let scope_ty = first.public_param_type(); // `TenantId`
    let scope_col = &first.column_name; // `"tenant_id"`

    let l_select_plain = LitStr::new(&sql::select_plain(table, fields), Span::call_site());

    // "tenant_id ASC, id ASC" — все компоненты PK в порядке #[pk(...)].
    let pk_order = {
        let mut parts = Vec::with_capacity(pk_indices.len());
        for &idx in pk_indices {
            parts.push(format!("{} ASC", fields[idx].column_name));
        }
        parts.join(", ")
    };
    let l_pk_order = LitStr::new(&pk_order, Span::call_site());

    Ok(quote! {
        impl #struct_ident {
            /// Плоский SELECT без `AS` — для `QueryBuilder`.
            pub const SQL_SELECT_PLAIN: &'static str = #l_select_plain;

            /// Динамический поиск с фильтром, сортировкой и пагинацией.
            ///
            /// **Гарантия:** всегда фильтрует по `tenant_id`. Даже если
            /// `filter` его не задаёт, он будет добавлен первым.
            ///
            /// Пагинация обязательна. `Page::new` клампит `limit` до
            /// `MAX_PAGE_LIMIT`.
            ///
            /// `ORDER BY` всегда заканчивается всеми компонентами PK —
            /// детерминированный порядок для LIMIT/OFFSET.
            pub async fn find_filtered<F, O>(
                pool: &sqlx::PgPool,
                #scope_name: #scope_ty,
                filter: F,
                order: O,
                page: ::lib_sqlx::Page,
            ) -> sqlx::Result<Vec<Self>>
            where
                F: ::lib_sqlx::SqlFilter,
                O: ::lib_sqlx::SqlOrder,
            {
                let mut qb = sqlx::QueryBuilder::new(Self::SQL_SELECT_PLAIN);
                qb.push(" WHERE TRUE");

                // Гарантированный tenant-scope. Биндится через AsDb,
                // чтобы работало с #[db_type(TenantId)] на поле.
                qb.push(" AND ");
                qb.push(#scope_col);
                qb.push(" = ");
                qb.push_bind(::lib_sqlx::AsDb::as_db(#scope_name));

                filter.apply(&mut qb);

                qb.push(" ORDER BY ");
                let wrote = order.push_columns(&mut qb);
                if wrote {
                    qb.push(", ");
                }
                qb.push(#l_pk_order);

                qb.push(" LIMIT ").push_bind(page.limit());
                qb.push(" OFFSET ").push_bind(page.offset());

                qb.build_query_as::<Self>()
                    .fetch_all(pool)
                    .await
            }
        }
    })
}

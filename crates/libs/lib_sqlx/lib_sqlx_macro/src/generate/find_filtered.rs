//! `find_filtered<'e, F, O>` — динамический поиск через `QueryBuilder`.
//!
//! Включается только при `feature = "filter"`.
//!
//! ## Соглашение о PK
//!
//! Если PK **составной** (`#[pk(a, b, ...)]`), первая часть считается
//! scope разграничения. Имя и тип поля не важны — это может быть
//! `tenant_id`, `org_id`, `guild_id`, `channel_id`, что угодно, лишь бы
//! поле было помечено `#[db_type]`.
//!
//! Одиночный PK (`#[pk(id)]`) означает глобальную модель — `find_filtered`
//! для неё не генерируется.
//!
//! Это то же соглашение, что используют `find_all_in_scope` /
//! `count_in_scope`: `scope_idx = pk_indices[0]`.
//!
//! ## Гарантии
//!
//! - Генерируется только для структур с **составным** PK, где первая
//!   часть помечена `#[db_type]`.
//! - `WHERE` всегда содержит `AND <first_pk_col> = $1`.
//! - `ORDER BY` всегда заканчивается **всеми** компонентами PK в порядке
//!   `#[pk(...)]`.
//!
//! ## Domain
//!
//! При `#[repo(domain(User))]`:
//! - `find_filtered` возвращает `Vec<User>`.
//! - `find_filtered_raw` возвращает `Vec<DbUser>`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::RepoAttrs;
use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let db = attrs.backend.database();
    // Одиночный PK — глобальная модель, scope не существует.
    if pk_indices.len() < 2 {
        return Ok(quote! {});
    }

    let first_pk_idx = pk_indices[0];
    let first = &fields[first_pk_idx];

    // Первая часть PK должна иметь #[db_type], чтобы `find_filtered`
    // работал с доменным типом, а не с сырым i64/Uuid.
    if first.db_type.is_none() {
        return Ok(quote! {});
    }

    let scope_name = &first.rust_name;
    let scope_ty = first.public_param_type();
    let scope_col = attrs.backend.identifier(&first.column_name);

    let l_select_plain = LitStr::new(
        &sql::select_plain(attrs.backend, table, fields),
        Span::call_site(),
    );

    let pk_order = {
        let mut parts = Vec::with_capacity(pk_indices.len());
        for &idx in pk_indices {
            parts.push(format!(
                "{} ASC",
                attrs.backend.identifier(&fields[idx].column_name)
            ));
        }
        parts.join(", ")
    };
    let l_pk_order = LitStr::new(&pk_order, Span::call_site());

    let (return_ty, convert_vec) = if let Some(domain) = &attrs.domain {
        (
            quote! { #domain },
            quote! { .into_iter().map(::core::convert::Into::into).collect() },
        )
    } else {
        (quote! { Self }, quote! {})
    };

    let main_method = quote! {
        /// Динамический поиск с фильтром, сортировкой и пагинацией.
        ///
        /// **Гарантия:** всегда фильтрует по первой части PK (scope).
        /// Даже если `filter` его не задаёт, он будет добавлен первым.
        ///
        /// Пагинация обязательна. `Page::new` клампит `limit` до
        /// `MAX_PAGE_LIMIT`.
        ///
        /// `ORDER BY` всегда заканчивается всеми компонентами PK —
        /// детерминированный порядок для LIMIT/OFFSET.
        ///
        /// **Runtime SQL:** использует `QueryBuilder`, не prepared
        /// statement. Не для горячего пути — для горячего есть
        /// `find_by_pk` / `find_all` / `find_all_in_scope`.
        pub async fn find_filtered<'e, F, O>(
            pool: impl sqlx::Executor<'e, Database = #db>,
            #scope_name: #scope_ty,
            filter: F,
            order: O,
            page: ::lib_sqlx::Page,
        ) -> sqlx::Result<Vec<#return_ty>>
        where
            F: ::lib_sqlx::SqlFilter<#db>,
            O: ::lib_sqlx::SqlOrder<#db>,
        {
            let mut qb = sqlx::QueryBuilder::<#db>::new(Self::SQL_SELECT_PLAIN);
            qb.push(" WHERE TRUE");
            qb.push(" AND ");
            qb.push(#scope_col);
            qb.push(" = ");
            qb.push_bind(::lib_sqlx::AsDb::as_db(#scope_name));
            filter.apply(&mut qb);
            qb.push(" ORDER BY ");
            let wrote = order.push_columns(&mut qb);
            if wrote { qb.push(", "); }
            qb.push(#l_pk_order);
            qb.push(" LIMIT ").push_bind(page.limit());
            qb.push(" OFFSET ").push_bind(page.offset());

            let rows = qb.build_query_as::<Self>()
                .fetch_all(pool)
                .await?;

            Ok(rows #convert_vec)
        }
    };

    let raw_method = if attrs.domain.is_some() {
        quote! {
            /// Как `find_filtered`, но возвращает сырую `Self`.
            pub async fn find_filtered_raw<'e, F, O>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #scope_name: #scope_ty,
                filter: F,
                order: O,
                page: ::lib_sqlx::Page,
            ) -> sqlx::Result<Vec<Self>>
            where
                F: ::lib_sqlx::SqlFilter<#db>,
                O: ::lib_sqlx::SqlOrder<#db>,
            {
                let mut qb = sqlx::QueryBuilder::<#db>::new(Self::SQL_SELECT_PLAIN);
                qb.push(" WHERE TRUE");
                qb.push(" AND ");
                qb.push(#scope_col);
                qb.push(" = ");
                qb.push_bind(::lib_sqlx::AsDb::as_db(#scope_name));
                filter.apply(&mut qb);
                qb.push(" ORDER BY ");
                let wrote = order.push_columns(&mut qb);
                if wrote { qb.push(", "); }
                qb.push(#l_pk_order);
                qb.push(" LIMIT ").push_bind(page.limit());
                qb.push(" OFFSET ").push_bind(page.offset());
                qb.build_query_as::<Self>()
                    .fetch_all(pool)
                    .await
            }
        }
    } else {
        quote! {}
    };

    Ok(quote! {
        impl #struct_ident {
            pub const SQL_SELECT_PLAIN: &'static str = #l_select_plain;

            #main_method
            #raw_method
        }
    })
}

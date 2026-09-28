//! `find_filtered<F, O>` — динамический поиск через `QueryBuilder`.
//!
//! Включается только при `feature = "filter"`.
//!
//! ## Гарантии
//!
//! - Генерируется только для структур, где первая часть PK — это
//!   `tenant_id` с `#[db_type(TenantId)]`.
//! - `WHERE` всегда содержит `AND tenant_id = $1`.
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

    let scope_name = &first.rust_name;
    let scope_ty = first.public_param_type();
    let scope_col = &first.column_name;

    let l_select_plain = LitStr::new(&sql::select_plain(table, fields), Span::call_site());

    let pk_order = {
        let mut parts = Vec::with_capacity(pk_indices.len());
        for &idx in pk_indices {
            parts.push(format!("{} ASC", fields[idx].column_name));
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
        pub async fn find_filtered<F, O>(
            pool: &sqlx::PgPool,
            #scope_name: #scope_ty,
            filter: F,
            order: O,
            page: ::lib_sqlx::Page,
        ) -> sqlx::Result<Vec<#return_ty>>
        where
            F: ::lib_sqlx::SqlFilter,
            O: ::lib_sqlx::SqlOrder,
        {
            let mut qb = sqlx::QueryBuilder::new(Self::SQL_SELECT_PLAIN);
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
            /// Как `find_filtered`, но возвращает сырую `DbUser`.
            pub async fn find_filtered_raw<F, O>(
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

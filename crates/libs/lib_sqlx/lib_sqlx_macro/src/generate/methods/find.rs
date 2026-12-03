//! Генерация `find_by_pk`, `find_all`, `find_all_in_scope`, `count_in_scope`,
//! `exists_by_pk`.
//!
//! При `#[repo(domain(User))]`:
//! - `find_by_pk` / `find_all` / `find_all_in_scope` возвращают `User`.
//! - `_raw`-версии возвращают `Self` (DbUser).
//! - `count_in_scope` / `exists_by_pk` — без изменений.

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
    let pk_params: Vec<_> = pk_indices
        .iter()
        .map(|&i| {
            let name = &fields[i].rust_name;
            let ty = fields[i].public_param_type();
            quote! { #name: #ty }
        })
        .collect();

    let pk_binds: Vec<_> = pk_indices
        .iter()
        .map(|&i| fields[i].db_bind_expr_param())
        .collect();

    let l_select = LitStr::new(
        &sql::select(attrs.backend, table, fields),
        Span::call_site(),
    );
    let l_select_by_pk = LitStr::new(
        &sql::select_by_pk(attrs.backend, table, fields, pk_indices),
        Span::call_site(),
    );
    let l_exists = LitStr::new(
        &sql::exists_by_pk(attrs.backend, table, fields, pk_indices),
        Span::call_site(),
    );

    // --- Возвращаемый тип для доменных методов ---

    let (return_ty, convert_opt, convert_vec) = if let Some(domain) = &attrs.domain {
        (
            quote! { #domain },
            quote! { .map(::core::convert::Into::into) },
            quote! { .into_iter().map(::core::convert::Into::into).collect() },
        )
    } else {
        (quote! { Self }, quote! {}, quote! {})
    };

    // --- scope методы (find_all_in_scope, count_in_scope) ---

    let scope_methods = if pk_indices.len() > 1 {
        let scope_idx = pk_indices[0];
        let scope_field = &fields[scope_idx];
        let scope_name = &scope_field.rust_name;
        let scope_ty = scope_field.public_param_type();
        let scope_bind = scope_field.db_bind_expr_param();

        let l_select_in_scope = LitStr::new(
            &sql::select_in_scope(attrs.backend, table, fields, scope_idx),
            Span::call_site(),
        );
        let l_count = LitStr::new(
            &sql::count_in_scope(attrs.backend, table, fields, scope_idx),
            Span::call_site(),
        );

        quote! {
            pub async fn find_all_in_scope<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #scope_name: #scope_ty,
            ) -> sqlx::Result<Vec<#return_ty>> {
                let rows = sqlx::query_as!(Self, #l_select_in_scope, #scope_bind)
                    .fetch_all(pool)
                    .await?;
                Ok(rows #convert_vec)
            }

            pub async fn count_in_scope<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #scope_name: #scope_ty,
            ) -> sqlx::Result<i64> {
                sqlx::query_scalar!(#l_count, #scope_bind)
                    .fetch_one(pool)
                    .await
            }
        }
    } else {
        quote! {}
    };

    // --- Основной impl ---

    let main_impl = quote! {
        impl #struct_ident {
            pub async fn find_by_pk<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #(#pk_params),*
            ) -> sqlx::Result<Option<#return_ty>> {
                let db = sqlx::query_as!(Self, #l_select_by_pk, #(#pk_binds),*)
                    .fetch_optional(pool)
                    .await?;
                Ok(db #convert_opt)
            }

            pub async fn find_all<'e>(pool: impl sqlx::Executor<'e, Database = #db>) -> sqlx::Result<Vec<#return_ty>> {
                let rows = sqlx::query_as!(Self, #l_select)
                    .fetch_all(pool)
                    .await?;
                Ok(rows #convert_vec)
            }

            #scope_methods

            pub async fn exists_by_pk<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #(#pk_params),*
            ) -> sqlx::Result<bool> {
                sqlx::query_scalar!(#l_exists, #(#pk_binds),*)
                    .fetch_one(pool)
                    .await
            }
        }
    };

    // --- _raw impl (только если есть домен) ---

    let raw_impl = if attrs.domain.is_some() {
        let raw_scope_methods = if pk_indices.len() > 1 {
            let scope_idx = pk_indices[0];
            let scope_field = &fields[scope_idx];
            let scope_name = &scope_field.rust_name;
            let scope_ty = scope_field.public_param_type();
            let scope_bind = scope_field.db_bind_expr_param();

            let l_select_in_scope = LitStr::new(
                &sql::select_in_scope(attrs.backend, table, fields, scope_idx),
                Span::call_site(),
            );

            quote! {
                pub async fn find_all_in_scope_raw<'e>(
                    pool: impl sqlx::Executor<'e, Database = #db>,
                    #scope_name: #scope_ty,
                ) -> sqlx::Result<Vec<Self>> {
                    sqlx::query_as!(Self, #l_select_in_scope, #scope_bind)
                        .fetch_all(pool)
                        .await
                }
            }
        } else {
            quote! {}
        };

        quote! {
            impl #struct_ident {
                pub async fn find_by_pk_raw<'e>(
                    pool: impl sqlx::Executor<'e, Database = #db>,
                    #(#pk_params),*
                ) -> sqlx::Result<Option<Self>> {
                    sqlx::query_as!(Self, #l_select_by_pk, #(#pk_binds),*)
                        .fetch_optional(pool)
                        .await
                }

                pub async fn find_all_raw<'e>(pool: impl sqlx::Executor<'e, Database = #db>) -> sqlx::Result<Vec<Self>> {
                    sqlx::query_as!(Self, #l_select)
                        .fetch_all(pool)
                        .await
                }

                #raw_scope_methods
            }
        }
    } else {
        quote! {}
    };

    Ok(quote! {
        #main_impl
        #raw_impl
    })
}

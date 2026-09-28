//! Генерация `find_by_pk`, `find_all`, `find_all_in_scope`, `count_in_scope`,
//! `exists_by_pk`.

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

    let l_select = LitStr::new(&sql::select(table, fields), Span::call_site());
    let l_select_by_pk = LitStr::new(
        &sql::select_by_pk(table, fields, pk_indices),
        Span::call_site(),
    );
    let l_exists = LitStr::new(
        &sql::exists_by_pk(table, fields, pk_indices),
        Span::call_site(),
    );

    let scope_methods = if pk_indices.len() > 1 {
        let scope_idx = pk_indices[0];
        let scope_field = &fields[scope_idx];
        let scope_name = &scope_field.rust_name;
        let scope_ty = scope_field.public_param_type();
        let scope_bind = scope_field.db_bind_expr_param();

        let l_select_in_scope = LitStr::new(
            &sql::select_in_scope(table, fields, scope_idx),
            Span::call_site(),
        );
        let l_count = LitStr::new(
            &sql::count_in_scope(table, fields, scope_idx),
            Span::call_site(),
        );

        quote! {
            pub async fn find_all_in_scope(
                pool: &sqlx::PgPool,
                #scope_name: #scope_ty,
            ) -> sqlx::Result<Vec<Self>> {
                sqlx::query_as!(Self, #l_select_in_scope, #scope_bind)
                    .fetch_all(pool)
                    .await
            }

            pub async fn count_in_scope(
                pool: &sqlx::PgPool,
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

    Ok(quote! {
        impl #struct_ident {
            pub async fn find_by_pk(
                pool: &sqlx::PgPool,
                #(#pk_params),*
            ) -> sqlx::Result<Option<Self>> {
                sqlx::query_as!(Self, #l_select_by_pk, #(#pk_binds),*)
                    .fetch_optional(pool)
                    .await
            }

            pub async fn find_all(pool: &sqlx::PgPool) -> sqlx::Result<Vec<Self>> {
                sqlx::query_as!(Self, #l_select)
                    .fetch_all(pool)
                    .await
            }

            #scope_methods

            pub async fn exists_by_pk(
                pool: &sqlx::PgPool,
                #(#pk_params),*
            ) -> sqlx::Result<bool> {
                sqlx::query_scalar!(#l_exists, #(#pk_binds),*)
                    .fetch_one(pool)
                    .await
            }
        }
    })
}

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(struct_ident: &Ident, table: &str, fields: &[FieldInfo]) -> Result<TokenStream> {
    let l_insert = LitStr::new(&sql::insert(table, fields), Span::call_site());

    // binds: только non-returning поля
    let binds: Vec<_> = fields
        .iter()
        .filter(|f| !f.returning)
        .map(|f| f.bind_expr())
        .collect();

    // returning types
    let returning_types: Vec<_> = fields
        .iter()
        .filter(|f| f.returning)
        .map(|f| f.rust_type.clone())
        .collect();

    // Нет returning → Result<()>
    if returning_types.is_empty() {
        return Ok(quote! {
            impl #struct_ident {
                pub async fn insert(
                    pool: &sqlx::PgPool,
                    item: Self,
                ) -> sqlx::Result<()> {
                    sqlx::query!(#l_insert, #(#binds),*)
                        .execute(pool)
                        .await?;
                    Ok(())
                }
            }
        });
    }

    // Один returning → Result<T>
    if returning_types.len() == 1 {
        let ty = &returning_types[0];
        return Ok(quote! {
            impl #struct_ident {
                pub async fn insert(
                    pool: &sqlx::PgPool,
                    item: Self,
                ) -> sqlx::Result<#ty> {
                    sqlx::query_scalar!(#l_insert, #(#binds),*)
                        .fetch_one(pool)
                        .await
                }
            }
        });
    }

    // Несколько returning → Result<(T1, T2, ...)>
    let tuple_ty = quote! { (#(#returning_types),*) };
    Ok(quote! {
        impl #struct_ident {
            pub async fn insert(
                pool: &sqlx::PgPool,
                item: Self,
            ) -> sqlx::Result<#tuple_ty> {
                sqlx::query_as!(#tuple_ty, #l_insert, #(#binds),*)
                    .fetch_one(pool)
                    .await
            }
        }
    })
}

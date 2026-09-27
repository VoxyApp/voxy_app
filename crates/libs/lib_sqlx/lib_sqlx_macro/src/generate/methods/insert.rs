use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(struct_ident: &Ident, table: &str, fields: &[FieldInfo]) -> Result<TokenStream> {
    let l_insert = LitStr::new(&sql::insert(table, fields), Span::call_site());

    let binds: Vec<_> = fields
        .iter()
        .filter(|f| !f.returning)
        .map(|f| f.bind_expr())
        .collect();

    let returning_fields: Vec<&FieldInfo> = fields.iter().filter(|f| f.returning).collect();

    // =========================================================
    // Нет returning → Result<()>
    // =========================================================
    if returning_fields.is_empty() {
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

    // =========================================================
    // Один returning → Result<T>
    // =========================================================
    if returning_fields.len() == 1 {
        let field = returning_fields[0];
        let raw_ty = field.raw_returning_type();
        let out_ty = field.returning_type();
        let raw_ident = quote! { raw };
        let convert = conversion_expr(field, &raw_ident);

        return Ok(quote! {
            impl #struct_ident {
                pub async fn insert(
                    pool: &sqlx::PgPool,
                    item: Self,
                ) -> sqlx::Result<#out_ty> {
                    let raw: #raw_ty = sqlx::query_scalar!(#l_insert, #(#binds),*)
                        .fetch_one(pool)
                        .await?;
                    Ok(#convert)
                }
            }
        });
    }

    // =========================================================
    // Несколько returning → Result<(T1, T2, ...)>
    // =========================================================
    let raw_tuple_ty = {
        let tys = returning_fields.iter().map(|f| f.raw_returning_type());
        quote! { (#(#tys),*) }
    };

    let out_tuple_ty = {
        let tys = returning_fields.iter().map(|f| f.returning_type());
        quote! { (#(#tys),*) }
    };

    let raw_idents: Vec<Ident> = (0..returning_fields.len())
        .map(|i| Ident::new(&format!("raw_{i}"), Span::call_site()))
        .collect();

    let destructure = quote! {
        let (#(#raw_idents),*) = raw_tuple;
    };

    let conversions = returning_fields
        .iter()
        .zip(&raw_idents)
        .filter_map(|(f, raw)| {
            if f.db_type.is_none() {
                return None;
            }
            let out_ty = f.returning_type();
            let raw_ident = quote! { #raw };
            let expr = conversion_expr(f, &raw_ident);
            Some(quote! {
                let #raw: #out_ty = #expr;
            })
        })
        .collect::<Vec<_>>();

    let tuple_out = quote! { (#(#raw_idents),*) };

    Ok(quote! {
        impl #struct_ident {
            pub async fn insert(
                pool: &sqlx::PgPool,
                item: Self,
            ) -> sqlx::Result<#out_tuple_ty> {
                let raw_tuple: #raw_tuple_ty =
                    sqlx::query_as!(#raw_tuple_ty, #l_insert, #(#binds),*)
                        .fetch_one(pool)
                        .await?;

                #destructure
                #(#conversions)*

                Ok(#tuple_out)
            }
        }
    })
}

/// Выражение для конверсии `raw` в доменный тип поля.
///
/// - без `#[db_type]`              → `raw`
/// - `#[db_type(T)]`               → `FromDb::from_db(raw)`
/// - `#[db_type(T, safe)]`         → `TryFromDb::try_from_db(raw).unwrap_or_default()`
/// - `#[db_type(T, safe)]` + Option → `raw.map(|v| TryFromDb::try_from_db(v).unwrap_or_default())`
fn conversion_expr(field: &FieldInfo, raw: &TokenStream) -> TokenStream {
    if field.db_type.is_none() {
        return quote! { #raw };
    }

    if field.db_type_safe {
        if FieldInfo::is_option_type(&field.rust_type) {
            quote! {
                (#raw).map(|v| ::lib_sqlx::TryFromDb::try_from_db(v).unwrap_or_default())
            }
        } else {
            quote! {
                ::lib_sqlx::TryFromDb::try_from_db(#raw).unwrap_or_default()
            }
        }
    } else {
        quote! {
            ::lib_sqlx::FromDb::from_db(#raw)
        }
    }
}

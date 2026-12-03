//! Генерация `insert(pool, NewXxx) -> Result<...>`.
//!
//! - Биндит только `insertable`-поля через `db_bind_expr_new`.
//! - `returning`-поля приходят из `RETURNING`:
//!   - 0 полей → `Result<()>`
//!   - 1 поле → `Result<T>`
//!   - N полей → `Result<(T1, ..., TN)>`
//! - Не генерируется для `partial`-структур.
//!
//! Сигнатура `item: NewXxx<'_>` (или `NewXxx` без lifetime, если ни одно
//! поле не заимствует).

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::RepoAttrs;
use crate::fields::{insertable_fields, needs_lifetime_for_insert, FieldInfo};
use crate::generate::sql;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let db = attrs.backend.database();
    let l_insert = LitStr::new(
        &sql::insert(attrs.backend, table, fields),
        Span::call_site(),
    );

    let new_ident = Ident::new(&format!("New{}", struct_ident), struct_ident.span());

    let insertable = insertable_fields(fields);
    let needs_lifetime = needs_lifetime_for_insert(fields);

    let new_ident_ty = if needs_lifetime {
        quote! { #new_ident<'_> }
    } else {
        quote! { #new_ident }
    };

    let binds: Vec<_> = insertable.iter().map(|f| f.db_bind_expr_new()).collect();

    let returning_fields: Vec<&FieldInfo> = fields.iter().filter(|f| f.returning).collect();

    // =========================================================
    // Нет returning → Result<()>
    // =========================================================
    if returning_fields.is_empty() {
        return Ok(quote! {
            impl #struct_ident {
                /// `INSERT` без `RETURNING`.
                pub async fn insert<'e>(
                    pool: impl sqlx::Executor<'e, Database = #db>,
                    item: #new_ident_ty,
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
                /// `INSERT ... RETURNING <одно поле>`.
                pub async fn insert<'e>(
                    pool: impl sqlx::Executor<'e, Database = #db>,
                    item: #new_ident_ty,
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
    let returning_names = returning_fields.iter().map(|field| &field.rust_name);
    let raw_columns = quote! { (#(row.#returning_names),*) };

    Ok(quote! {
        impl #struct_ident {
            /// `INSERT ... RETURNING <несколько полей>`.
            pub async fn insert<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                item: #new_ident_ty,
            ) -> sqlx::Result<#out_tuple_ty> {
                let row = sqlx::query!(#l_insert, #(#binds),*)
                    .fetch_one(pool)
                    .await?;
                let raw_tuple: #raw_tuple_ty = #raw_columns;

                #destructure
                #(#conversions)*

                Ok(#tuple_out)
            }
        }
    })
}

/// Выражение для конверсии `raw` в доменный тип поля.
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

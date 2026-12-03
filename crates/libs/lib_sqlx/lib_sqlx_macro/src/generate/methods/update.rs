//! Генерация `update(pool, UpdateXxx) -> Result<bool>`.
//!
//! - `SET` — `is_set_clause()`-поля: не PK, не `returning`, не `update_skip`.
//! - `WHERE` — PK-компоненты в порядке `#[pk(...)]`.
//! - Не генерируется, если `has_set_fields() == false`.
//!
//! Сигнатура `item: UpdateXxx<'_>` (или `UpdateXxx` без lifetime, если
//! ни одно поле не заимствует).

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::RepoAttrs;
use crate::fields::{needs_lifetime_for_update, FieldInfo};
use crate::generate::sql;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let db = attrs.backend.database();
    let l_update = LitStr::new(
        &sql::update(attrs.backend, table, fields, pk_indices),
        Span::call_site(),
    );

    let update_ident = Ident::new(&format!("Update{}", struct_ident), struct_ident.span());

    let pk_set: std::collections::HashSet<usize> = pk_indices.iter().copied().collect();

    let needs_lifetime = needs_lifetime_for_update(fields, pk_indices);

    let update_ident_ty = if needs_lifetime {
        quote! { #update_ident<'_> }
    } else {
        quote! { #update_ident }
    };

    // SET: is_set_clause() — не PK, не returning, не update_skip.
    let set_binds: Vec<_> = fields
        .iter()
        .enumerate()
        .filter(|(i, f)| f.is_set_clause(pk_set.contains(i)))
        .map(|(_, f)| f.db_bind_expr_update())
        .collect();

    // WHERE: PK-компоненты в порядке #[pk(...)].
    let pk_binds: Vec<_> = pk_indices
        .iter()
        .map(|&i| fields[i].db_bind_expr_update())
        .collect();

    Ok(quote! {
        impl #struct_ident {
            /// `UPDATE` по PK.
            ///
            /// Возвращает `true`, если строка была обновлена (`rows_affected > 0`).
            pub async fn update<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                item: #update_ident_ty,
            ) -> sqlx::Result<bool> {
                let res = sqlx::query!(#l_update, #(#set_binds,)* #(#pk_binds),*)
                    .execute(pool)
                    .await?;
                Ok(res.rows_affected() > 0)
            }
        }
    })
}

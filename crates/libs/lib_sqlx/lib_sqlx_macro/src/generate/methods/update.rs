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
    let l_update = LitStr::new(&sql::update(table, fields, pk_indices), Span::call_site());

    // SET-поля: все, кроме PK, в порядке объявления — `item.field`
    let set_binds: Vec<_> = fields
        .iter()
        .enumerate()
        .filter(|(i, _)| !pk_indices.contains(i))
        .map(|(_, f)| f.bind_expr())
        .collect();

    // WHERE-поля: PK-компоненты, в порядке #[pk(...)] — `item.field`
    let pk_binds: Vec<_> = pk_indices
        .iter()
        .map(|&i| fields[i].bind_expr())
        .collect();

    Ok(quote! {
        impl #struct_ident {
            pub async fn update(
                pool: &sqlx::PgPool,
                item: &Self,
            ) -> sqlx::Result<bool> {
                let res = sqlx::query!(#l_update, #(#set_binds,)* #(#pk_binds),*)
                    .execute(pool)
                    .await?;
                Ok(res.rows_affected() > 0)
            }
        }
    })
}

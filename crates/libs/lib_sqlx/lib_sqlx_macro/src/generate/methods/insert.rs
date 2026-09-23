use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(struct_ident: &Ident, table: &str, fields: &[FieldInfo]) -> Result<TokenStream> {
    let sql_insert = sql::insert(table, fields);
    let l_insert = LitStr::new(&sql_insert, Span::call_site());

    let binds = fields.iter().map(|f| f.bind_expr());

    Ok(quote! {
        impl #struct_ident {
            pub async fn insert(
                pool: &sqlx::PgPool,
                item: &Self,
            ) -> sqlx::Result<()> {
                sqlx::query!(#l_insert, #(#binds),*)
                    .execute(pool)
                    .await?;
                Ok(())
            }
        }
    })
}

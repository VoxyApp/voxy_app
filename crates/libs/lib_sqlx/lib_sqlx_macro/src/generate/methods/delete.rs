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

    let l_delete = LitStr::new(
        &sql::delete_by_pk(attrs.backend, table, fields, pk_indices),
        Span::call_site(),
    );

    Ok(quote! {
        impl #struct_ident {
            pub async fn delete_by_pk<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #(#pk_params),*
            ) -> sqlx::Result<bool> {
                let res = sqlx::query!(#l_delete, #(#pk_binds),*)
                    .execute(pool)
                    .await?;
                Ok(res.rows_affected() > 0)
            }
        }
    })
}

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::attrs::RepoAttrs;
use crate::fields::FieldInfo;

mod delete;
mod find;
mod find_by_field;
mod insert;
mod update;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let find = find::generate(struct_ident, table, fields, pk_indices)?;
    let update = update::generate(struct_ident, table, fields, pk_indices)?;
    let delete = delete::generate(struct_ident, table, fields, pk_indices)?;

    let insert = if attrs.partial {
        quote! {}
    } else {
        insert::generate(struct_ident, table, fields)?
    };

    // scope = pk_indices[0], если PK композитный
    let scope_idx = if pk_indices.len() > 1 {
        Some(pk_indices[0])
    } else {
        None
    };

    // методы для #[unique] / #[index] на полях
    let mut indexed_methods = Vec::new();
    for (i, f) in fields.iter().enumerate() {
        if let Some(kind) = f.index_kind {
            indexed_methods.push(find_by_field::generate(
                struct_ident,
                table,
                fields,
                kind,
                i,
                scope_idx,
            )?);
        }
    }

    let indexed_impl = if indexed_methods.is_empty() {
        quote! {}
    } else {
        quote! {
            impl #struct_ident {
                #(#indexed_methods)*
            }
        }
    };

    Ok(quote! {
        #find
        #insert
        #update
        #delete
        #indexed_impl
    })
}

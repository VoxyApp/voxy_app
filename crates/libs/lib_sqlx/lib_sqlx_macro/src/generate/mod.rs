use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Result};

use crate::attrs::{parse_repo_attrs, parse_table};
use crate::fields::collect;

mod accessors;
#[cfg(feature = "filter")]
mod find_filtered;
mod methods;
mod sql;

pub fn expand(input: DeriveInput) -> Result<TokenStream> {
    let struct_ident = input.ident.clone();
    let table = parse_table(&input)?;
    let attrs = parse_repo_attrs(&input)?;
    let collected = collect(&input, &attrs)?;

    let sql_consts = sql::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let methods = methods::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let accessors = accessors::generate(&struct_ident, &collected.fields)?;

    #[cfg(feature = "filter")]
    let filtered = find_filtered::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
    )?;

    #[cfg(not(feature = "filter"))]
    let filtered = quote! {};

    Ok(quote! {
        #sql_consts
        #methods
        #accessors
        #filtered
    })
}

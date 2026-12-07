//! Общие утилиты макроса.

use proc_macro2::{TokenStream as TokenStream2, TokenTree};
use quote::{format_ident, quote};
use syn::Ident;

use crate::attrs::ModelAttrs;

/// Путь к runtime-крейту (поддерживает переименованную зависимость через `crate_path`).
pub fn krate(model: &ModelAttrs) -> TokenStream2 {
    match &model.crate_path {
        Some(p) => quote!(#p),
        None => quote!(::lib_codec),
    }
}

pub fn to_snake(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_uppercase() {
            if i != 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Упоминает ли тип один из generic-параметров (рекурсивный обход токенов).
pub fn mentions_param(ts: TokenStream2, params: &[Ident]) -> bool {
    ts.into_iter().any(|tt| match tt {
        TokenTree::Ident(i) => params.contains(&i),
        TokenTree::Group(g) => mentions_param(g.stream(), params),
        _ => false,
    })
}

pub fn marker_mod_ident(src: &Ident) -> Ident {
    format_ident!("__mp_fields_{}", to_snake(&src.to_string()))
}

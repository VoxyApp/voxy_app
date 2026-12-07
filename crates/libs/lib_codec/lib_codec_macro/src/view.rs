//! Byte-view: структура, все поля которой — `#[messagepack(input = ..)]` /
//! `input = a..b`. Это decode-only срезы одного явно переданного top-level `Bytes`,
//! а не wire-поля. Границы проверяются, перекрытия разрешены (общий владелец).

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{spanned::Spanned, DataStruct, DeriveInput, Error, Expr, ExprRange, Result};

use crate::attrs::{FieldAttrs, ModelAttrs};
use crate::common::krate;

pub fn expand(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    if !input.generics.params.is_empty() {
        return Err(Error::new(input.generics.span(), "byte views cannot be generic"));
    }
    if !model.hooks.is_empty() || model.context.is_some() || model.of.is_some() {
        return Err(Error::new(input.span(), "byte views support no hooks, context or `of`"));
    }
    let syn::Fields::Named(named) = &data.fields else {
        return Err(Error::new(input.span(), "byte views need named fields"));
    };
    let k = krate(model);
    let ident = &input.ident;

    let mut slices = Vec::new();
    let mut names = Vec::new();
    for f in &named.named {
        let a = FieldAttrs::parse(f)?;
        let Some(range) = &a.input else {
            return Err(Error::new(
                f.span(),
                "in a byte view every field needs `input = ..` or `input = a..b` (wire fields cannot be mixed in)",
            ));
        };
        if a.with.is_some() || a.default.is_some() || a.has_constraints() || a.raw || a.payload.is_some() {
            return Err(Error::new(f.span(), "`input` fields accept no other attributes"));
        }
        let ty = &f.ty;
        if !quote!(#ty).to_string().replace(' ', "").ends_with("Bytes") {
            return Err(Error::new(ty.span(), "`input` fields must be `Bytes`"));
        }
        let Some(id) = &f.ident else {
            return Err(Error::new(f.span(), "byte view fields must be named"));
        };
        let (lo, hi) = bounds(range, &k)?;
        slices.push(quote! {
            let #id = {
                let (lo, hi): (usize, usize) = (#lo, #hi);
                if lo > hi || hi > len {
                    return Err(#k::WireError::new(#k::WireErrorKind::OutOfRange, lo.min(len)));
                }
                bytes.slice(lo..hi)
            };
        });
        names.push(id);
    }

    Ok(quote! {
        impl #ident {
            /// Срезы одного top-level `Bytes`; все границы проверены, без клампа.
            pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                Self::decode_ref(&bytes)
            }

            pub fn decode_ref(bytes: &#k::bytes::Bytes) -> #k::WireResult<Self> {
                let len = bytes.len();
                #(#slices)*
                Ok(Self { #(#names),* })
            }
        }
    })
}

/// (нижняя, верхняя-исключая) как выражения `usize`; `..=end` — checked.
fn bounds(r: &ExprRange, k: &TokenStream2) -> Result<(TokenStream2, TokenStream2)> {
    let expr = |e: &Option<Box<Expr>>| e.as_ref().map(|b| quote!((#b) as usize));
    let lo = expr(&r.start).unwrap_or_else(|| quote!(0usize));
    let hi = match (&r.end, &r.limits) {
        (None, _) => quote!(len),
        (Some(e), syn::RangeLimits::HalfOpen(_)) => quote!((#e) as usize),
        (Some(e), syn::RangeLimits::Closed(_)) => quote! {
            match ((#e) as usize).checked_add(1) {
                Some(v) => v,
                None => return Err(#k::WireError::new(#k::WireErrorKind::OutOfRange, 0)),
            }
        },
    };
    Ok((lo, hi))
}

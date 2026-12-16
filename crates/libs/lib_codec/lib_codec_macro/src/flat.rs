//! Плоский (flat) wire: `#[codec(flat)]` на модели.
//!
//! Генерирует `FlatEncode`/`FlatDecode` impls. Для all-fixed-width моделей —
//! ещё и `FlatModel::LEN` (const), с compile-time assert'ом в тестах.
//! mp-пути не трогает: flat читает/пишет через отдельные `*_flat` методы
//! Reader/Writer (fixed-width LE, без тегов, без varint).

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{spanned::Spanned, DataStruct, DeriveInput, Error, Type};

use crate::attrs::{FieldAttrs, ModelAttrs};
use crate::common::{krate, to_snake};
use crate::fields::FieldSet;

fn is_fixed_width(ty: &Type) -> bool {
    let s = quote!(#ty).to_string().replace(' ', "");
    matches!(s.as_str(), "u8"|"i8"|"u16"|"i16"|"u32"|"i32"|"u64"|"i64"|"bool"|"f32"|"f64")
}

fn fixed_width_bytes(ty: &Type) -> Option<usize> {
    match quote!(#ty).to_string().replace(' ', "").as_str() {
        "u8"|"i8"|"bool" => Some(1),
        "u16"|"i16" => Some(2),
        "u32"|"i32"|"f32" => Some(4),
        "u64"|"i64"|"f64" => Some(8),
        _ => None,
    }
}

pub fn expand_struct(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> syn::Result<TokenStream2> {
    let ident = &input.ident;
    let k = krate(model);
    let fs = FieldSet::parse(&data.fields, &[], false)?;
    if fs.total() == 0 {
        return Err(Error::new(input.span(), "flat models need at least one field"));
    }
    for f in &fs.list {
        let a = &f.attrs;
        if a.with.is_some() {
            return Err(Error::new(f.binder.span(), "flat field cannot use `with = adapter` (adapters have mp semantics)"));
        }
        if a.raw {
            return Err(Error::new(f.binder.span(), "flat field cannot use `raw` (raw is mp-only)"));
        }
        if a.payload.is_some() {
            return Err(Error::new(f.binder.span(), "flat field cannot use `payload(..)` (dispatch is mp-only)"));
        }
        if a.input.is_some() {
            return Err(Error::new(f.binder.span(), "flat field cannot use `input = ..` (byte-view is mp-only)"));
        }
    }

    let all_fixed = fs.list.iter().all(|f| is_fixed_width(&f.ty));
    let len_const = if all_fixed {
        let sum: usize = fs.list.iter().map(|f| fixed_width_bytes(&f.ty).unwrap()).sum();
        quote! { impl #k::FlatModel for #ident { const LEN: usize = #sum; } }
    } else {
        quote! {}
    };

    let names: Vec<_> = fs.list.iter().map(|f| &f.binder).collect();
    let enc = fs.list.iter().map(|f| encode_field(&k, f));
    let dec = fs.list.iter().map(|f| decode_field(&k, f));

    Ok(quote! {
        impl #k::FlatEncode for #ident {
            fn flat_encode(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                #(#enc)*
                Ok(())
            }
        }

        impl #k::FlatDecode for #ident {
            fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                #(#dec)*
                Ok(Self { #(#names),* })
            }
        }

        #len_const
    })
}

fn encode_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let id = &f.binder;
    let ty = &f.ty;
    let s = quote!(#ty).to_string().replace(' ', "");
    match s.as_str() {
        "u8" => quote!(w.write_u8_flat(self.#id);),
        "i8" => quote!(w.write_i8_flat(self.#id as i8);),
        "u16" => quote!(w.write_u16_flat(self.#id);),
        "i16" => quote!(w.write_i16_flat(self.#id);),
        "u32" => quote!(w.write_u32_flat(self.#id);),
        "i32" => quote!(w.write_i32_flat(self.#id);),
        "u64" => quote!(w.write_u64_flat(self.#id);),
        "i64" => quote!(w.write_i64_flat(self.#id);),
        "bool" => quote!(w.write_bool_flat(self.#id);),
        "f32" => quote!(w.write_f32_flat(self.#id);),
        "f64" => quote!(w.write_f64_flat(self.#id);),
        _ => quote!(<#ty as #k::FlatEncode>::flat_encode(&self.#id, w);),
    }
}

fn decode_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let id = &f.binder;
    let name = &f.label;
    let ty = &f.ty;
    let s = quote!(#ty).to_string().replace(' ', "");
    let read = match s.as_str() {
        "u8" => quote!(r.read_u8_flat()),
        "i8" => quote!(r.read_i8_flat()),
        "u16" => quote!(r.read_u16_flat()),
        "i16" => quote!(r.read_i16_flat()),
        "u32" => quote!(r.read_u32_flat()),
        "i32" => quote!(r.read_i32_flat()),
        "u64" => quote!(r.read_u64_flat()),
        "i64" => quote!(r.read_i64_flat()),
        "bool" => quote!(r.read_bool_flat()),
        "f32" => quote!(r.read_f32_flat()),
        "f64" => quote!(r.read_f64_flat()),
        _ => quote!(<#ty as #k::FlatDecode>::flat_decode(r)),
    };
    quote! { let #id: #ty = #read.map_err(|e| e.in_field(stringify!(#k), #name))?; }
}

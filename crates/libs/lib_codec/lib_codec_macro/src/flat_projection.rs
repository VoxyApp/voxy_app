//! Flat projection: `#[codec(flat)]` + `of = Source`.
//!
//! Источник — flat-структура из `flat::expand_struct`.
//! Порядок полей в проекции не важен (могут быть перетасованы, разрежены или дублированы):
//! вся геометрия (`OFFSET` и `LEN`) берётся из маркеров главной модели (`FlatSourceField`).
//! `to_bytes` и `from_bytes` работают напрямую со стековым массивом / срезом без `Reader`/`Writer`.

use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::{spanned::Spanned, DataStruct, DeriveInput, Error, Result};

use crate::attrs::{FieldAttrs, ModelAttrs};
use crate::common::{krate, marker_mod_ident, to_snake};

struct FlatDestField<'a> {
    id: &'a syn::Ident,
    ty: &'a syn::Type,
}

pub fn expand(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    let Some(of) = &model.of else {
        return Err(Error::new(input.span(), "internal: flat projection without `of`"));
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new(input.generics.span(), "flat projections cannot be generic"));
    }
    if !model.hooks.is_empty() || model.golden.is_some() || model.test_cases.is_some() || model.context.is_some() {
        return Err(Error::new(input.span(), "flat projection: only `of`, `name`, `flat`, `encode_as_full`, `test` are allowed"));
    }
    if model.codec != Some(crate::attrs::CodecFormat::Flat) {
        return Err(Error::new(input.span(), "flat projection needs `#[codec(flat)]`"));
    }
    let syn::Fields::Named(named) = &data.fields else {
        return Err(Error::new(input.span(), "flat projections need named fields"));
    };

    let k = krate(model);
    let ident = &input.ident;
    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));

    let mut fields = Vec::new();
    for f in &named.named {
        let a = FieldAttrs::parse(f)?;
        if a.with.is_some()
            || a.default.is_some()
            || a.has_constraints()
            || a.raw
            || a.payload.is_some()
            || a.input.is_some()
            || a.rest
        {
            return Err(Error::new(f.span(), "flat projection fields inherit the source codec; no attributes allowed"));
        }
        let Some(id) = f.ident.as_ref() else {
            return Err(Error::new(f.span(), "flat projection fields must be named"));
        };
        fields.push(FlatDestField { id, ty: &f.ty });
    }
    if fields.is_empty() {
        return Err(Error::new(input.span(), "a flat projection needs at least one field"));
    }

    let Some(last_seg) = of.segments.last() else {
        return Err(Error::new(of.span(), "invalid `of` path"));
    };
    let src_ident = marker_mod_ident(&last_seg.ident);
    let src = quote!(#src_ident);

    let names: Vec<&syn::Ident> = fields.iter().map(|f| f.id).collect();
    let tys: Vec<&syn::Type> = fields.iter().map(|f| f.ty).collect();

    // MIN_LEN = const_max(OFFSET_i + LEN_i) по всем выбранным полям проекции.
    let min_len_terms: Vec<TokenStream2> = names
        .iter()
        .map(|id| {
            quote!(<#src::#id as #k::FlatSourceField>::OFFSET + <#src::#id as #k::FlatSourceField>::LEN)
        })
        .collect();
    let min_len_expr = min_len_terms
        .into_iter()
        .reduce(|acc, term| quote!(#k::const_max(#acc, #term)))
        .unwrap_or_else(|| quote!(0usize));

    // Проверка совпадения типов с главной моделью на этапе компиляции.
    let type_checks: Vec<TokenStream2> = fields
        .iter()
        .map(|f| {
            let (id, ty) = (f.id, f.ty);
            quote! {
                const _: () = {
                    #[allow(dead_code)]
                    fn same_type(x: <#src::#id as #k::FlatSourceField>::Ty) -> #ty { x }
                };
            }
        })
        .collect();

    // Прямое чтение по константным OFFSET и LEN главной модели.
    let reads: Vec<TokenStream2> = fields
        .iter()
        .map(|f| {
            let id = f.id;
            let ty = f.ty;
            quote! {
                let #id: #ty = {
                    const OFF: usize = <#src::#id as #k::FlatSourceField>::OFFSET;
                    const W: usize = <#src::#id as #k::FlatSourceField>::LEN;
                    <#ty as #k::FixedFlat<W>>::decode_fixed(#k::read_array::<W>(bytes, OFF))?
                };
            }
        })
        .collect();

    // Прямая запись по константным OFFSET и LEN главной модели.
    let writes: Vec<TokenStream2> = fields
        .iter()
        .map(|f| {
            let id = f.id;
            let ty = f.ty;
            quote! {
                {
                    const OFF: usize = <#src::#id as #k::FlatSourceField>::OFFSET;
                    const W: usize = <#src::#id as #k::FlatSourceField>::LEN;
                    <#ty as #k::FixedFlat<W>>::encode_fixed(&self.#id, #k::write_array::<W>(&mut b, OFF));
                }
            }
        })
        .collect();

    let _ = &tys;
    let tests = flat_projection_tests(model, ident, &fields, &k, &label)?;

    Ok(quote! {
        #(#type_checks)*

        impl #ident {
            pub const MIN_LEN: usize = #min_len_expr;

            /// Прямое чтение выбранных полей по константным смещениям источника.
            /// Одна проверка длины, пропущенные поля не читаются.
            #[inline]
            pub fn from_bytes(bytes: &[u8]) -> #k::WireResult<Self> {
                if bytes.len() < Self::MIN_LEN {
                    return Err(#k::WireError::new(#k::WireErrorKind::UnexpectedEof, 0));
                }
                #(#reads)*
                Ok(Self { #(#names),* })
            }

            /// Прямая проекция полей в буфер `[u8; MIN_LEN]` по константным смещениям источника.
            #[inline]
            pub fn to_bytes(&self) -> [u8; Self::MIN_LEN] {
                let mut b = [0u8; Self::MIN_LEN];
                #(#writes)*
                b
            }

            #[inline]
            pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                Self::from_bytes(bytes.as_ref())
            }

            #[inline]
            pub fn decode_ref(bytes: &#k::bytes::Bytes) -> #k::WireResult<Self> {
                Self::from_bytes(bytes.as_ref())
            }

            #[inline]
            pub fn decode_prefix(bytes: &#k::bytes::Bytes) -> #k::WireResult<(Self, usize)> {
                let v = Self::from_bytes(bytes.as_ref())?;
                Ok((v, Self::MIN_LEN))
            }
        }

        impl #k::FlatModel for #ident {
            const LEN: usize = Self::MIN_LEN;
        }

        impl #k::FixedFlat<{ Self::MIN_LEN }> for #ident {
            #[inline(always)]
            fn encode_fixed(&self, dst: &mut [u8; Self::MIN_LEN]) {
                *dst = self.to_bytes();
            }
            #[inline(always)]
            fn decode_fixed(src: &[u8; Self::MIN_LEN]) -> #k::WireResult<Self> {
                Self::from_bytes(src.as_slice())
            }
        }

        impl #k::FlatEncode for #ident {
            #[inline]
            fn flat_encode(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                w.write_raw_value(&self.to_bytes());
                Ok(())
            }
        }

        impl #k::FlatDecode for #ident {
            const COMPLETE: bool = false;
            #[inline]
            fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                let v = Self::from_bytes(r.remaining_slice())?;
                r.skip_bytes(Self::MIN_LEN)?;
                Ok(v)
            }
        }

        #tests
    })
}

fn flat_projection_tests(
    model: &ModelAttrs,
    ident: &syn::Ident,
    fields: &[FlatDestField],
    k: &TokenStream2,
    label: &str,
) -> Result<TokenStream2> {
    let mut out = Vec::new();
    for (i, t) in model.tests.iter().enumerate() {
        let (Some(source), Some(cases)) = (&t.source, &t.cases) else {
            return Err(Error::new(
                ident.span(),
                "flat projection tests use `test(source = Type, cases = path)`",
            ));
        };
        let mod_name = format_ident!("__flat_projection_tests_{}_{}", to_snake(&ident.to_string()), i);
        let compare = fields.iter().map(|f| {
            let id = f.id;
            let msg = format!("flat projection field `{id}` differs from the source");
            quote!(assert_eq!(p.#id, src.#id, #msg);)
        });
        out.push(quote! {
            #[cfg(test)]
            #[allow(non_snake_case, unused_imports)]
            mod #mod_name {
                use super::*;

                fn __flat_sources() -> ::std::vec::Vec<#source> {
                    let v: ::std::vec::Vec<#source> = ::core::iter::IntoIterator::into_iter(#cases()).collect();
                    assert!(!v.is_empty(), "test cases hook returned no values");
                    v
                }

                #[test]
                fn flat_projection_equals_selected_source_fields() {
                    for src in __flat_sources() {
                        let mut w = #k::Writer::new();
                        <#source as #k::FlatEncode>::flat_encode(&src, &mut w).expect("encode source");
                        let bytes = w.into_bytes();
                        let p = #ident::from_bytes(bytes.as_ref()).expect("decode projection");
                        #(#compare)*
                        let (_, off) = #ident::decode_prefix(&bytes).expect("decode_prefix");
                        assert_eq!(off, #ident::MIN_LEN, "prefix offset == projection MIN_LEN");
                    }
                }

                #[test]
                fn flat_prefix_truncations_are_rejected() {
                    for src in __flat_sources() {
                        let mut w = #k::Writer::new();
                        <#source as #k::FlatEncode>::flat_encode(&src, &mut w).expect("encode source");
                        let bytes = w.into_bytes();
                        for cut in 0..#ident::MIN_LEN {
                            assert!(
                                #ident::from_bytes(&bytes.as_ref()[..cut]).is_err(),
                                "cut {cut} inside the selected projection must be rejected ({label})"
                            );
                        }
                    }
                }
            }
        });
    }
    Ok(quote!(#(#out)*))
}

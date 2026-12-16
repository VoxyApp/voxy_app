//! Плоский (flat) wire: `#[codec(flat)]` на модели.
//!
//! Генерирует `FlatEncode`/`FlatDecode` impls. Для all-fixed-width моделей —
//! ещё `FlatModel::LEN`, `FixedFlat<LEN>`, `to_bytes`/`from_bytes` (прямой доступ
//! по константным смещениям через `read_array`/`write_array`, без Reader/Writer/аллокаций).

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{spanned::Spanned, DataStruct, DeriveInput, Error};

use crate::attrs::ModelAttrs;
use crate::common::{krate, marker_mod_ident, to_snake};
use crate::fields::{constraint_expr, FieldSet};

#[inline]
fn is_rest(f: &crate::fields::Field<'_>) -> bool {
    f.attrs.rest
}

#[inline]
fn is_fixed(f: &crate::fields::Field<'_>) -> bool {
    !is_rest(f)
}

pub fn expand_struct(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> syn::Result<TokenStream2> {
    let ident = &input.ident;
    let k = krate(model);
    let fs = FieldSet::parse(&data.fields, &[], false)?;
    let is_tuple = matches!(data.fields, syn::Fields::Unnamed(_));
    if model.transparent && fs.total() != 1 {
        return Err(Error::new(input.span(), "`transparent` requires a struct with a single field"));
    }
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
        if a.rest && a.codec != Some(crate::attrs::CodecFormat::Flat) {
            return Err(Error::new(f.binder.span(), "`#[codec(rest)]` is only valid on flat fields"));
        }
    }

    let rest_count = fs.list.iter().filter(|f| f.attrs.rest).count();
    if rest_count > 1 {
        return Err(Error::new(input.span(), "flat model can have at most one `#[codec(rest)]` field"));
    }
    if let Some(idx) = fs.list.iter().position(|f| f.attrs.rest) {
        if idx != fs.list.len() - 1 {
            return Err(Error::new(fs.list[idx].binder.span(), "`#[codec(rest)]` must be the last field of a flat struct"));
        }
        let rest_ty = &fs.list[idx].ty;
        let rest_ty_str = quote::quote!(#rest_ty).to_string().replace(' ', "");
        if !rest_ty_str.contains("Bytes") {
            return Err(Error::new(fs.list[idx].binder.span(), "`#[codec(rest)]` field must be `Bytes` (trailing payload)"));
        }
    }

    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));
    let decode_checks: Vec<TokenStream2> = fs.list.iter().filter_map(|f| {
        let id = &f.binder;
        let name = &f.label;
        constraint_expr(f, &k, quote!(&#id))
            .map(|c| quote!( #c.map_err(|kind| #k::WireError::new(kind, 0)).in_field(#label, #name)?; ))
    }).collect();

    let hooks_encode = crate::hooks::calls(&k, &label, &model.hooks, false, Some(&fs), false)?;
    let hooks_decode = crate::hooks::calls(&k, &label, &model.hooks, true, Some(&fs), false)?;

    let has_rest = fs.list.iter().any(is_rest);
    let all_fixed = !has_rest;

    // Сумма ширин fixed-полей через FlatModel::LEN.
    let total_fixed_expr = {
        let terms = fs.list.iter().filter(|f| is_fixed(f)).map(|f| {
            let ty = f.ty;
            quote!(<#ty as #k::FlatModel>::LEN)
        });
        quote!(0usize #(+ #terms)*)
    };

    let binders: Vec<_> = fs.list.iter().map(|f| &f.binder).collect();
    let construct = if is_tuple {
        quote!(Self(#(#binders),*))
    } else {
        quote!(Self { #(#binders),* })
    };

    let markers = flat_field_markers(input, &fs, &k);

    // ---- Стековые to_bytes / from_bytes (без Reader/Writer и аллокаций) ----
    let (to_bytes_impl, from_bytes_impl) = if all_fixed {
        let writes: Vec<TokenStream2> = fs.list.iter().map(|f| const_write_field(&k, f)).collect();
        let reads: Vec<TokenStream2> = fs.list.iter().map(|f| const_read_field(&k, f)).collect();
        let len = total_fixed_expr.clone();

        let to_body = quote! {
            impl #ident {
                #[inline]
                pub fn to_bytes(&self) -> [u8; #len] {
                    let mut b = [0u8; #len];
                    let mut off: usize = 0;
                    #(#hooks_encode)*
                    #(#writes)*
                    b
                }

                #[inline(always)]
                pub fn flat_to_bytes(&self) -> [u8; #len] {
                    self.to_bytes()
                }
            }
        };

        let from_body = quote! {
            impl #ident {
                #[inline]
                pub fn from_bytes(bytes: &[u8]) -> #k::WireResult<Self> {
                    if bytes.len() < #len {
                        return Err(#k::WireError::new(#k::WireErrorKind::UnexpectedEof, 0));
                    }
                    let mut off: usize = 0;
                    #(#reads)*
                    #(#decode_checks)*
                    let __model = #construct;
                    #(#hooks_decode)*
                    Ok(__model)
                }

                #[inline(always)]
                pub fn flat_from_bytes(bytes: &[u8]) -> #k::WireResult<Self> {
                    Self::from_bytes(bytes)
                }
            }
        };

        (to_body, from_body)
    } else {
        (quote! {}, quote! {})
    };

    let len_const = if all_fixed {
        quote! { impl #k::FlatModel for #ident { const LEN: usize = #total_fixed_expr; } }
    } else {
        quote! {}
    };

    let fixed_flat_impl = if all_fixed {
        let len = total_fixed_expr.clone();
        quote! {
            impl #k::FixedFlat<{ #len }> for #ident {
                #[inline(always)]
                fn encode_fixed(&self, dst: &mut [u8; #len]) {
                    *dst = self.to_bytes();
                }
                #[inline(always)]
                fn decode_fixed(src: &[u8; #len]) -> #k::WireResult<Self> {
                    Self::from_bytes(src.as_slice())
                }
            }
        }
    } else {
        quote! {}
    };

    // ---- FlatEncode / FlatDecode (совместимость с Writer/Reader) ----
    let flat_encode_body = if all_fixed {
        quote! {
            #[inline]
            fn flat_encode(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                w.write_raw_value(&self.to_bytes());
                Ok(())
            }
        }
    } else {
        let enc = fs.list.iter().map(|f| encode_field(&k, f));
        quote! {
            #[inline]
            fn flat_encode(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                #(#hooks_encode)*
                #(#enc)*
                Ok(())
            }
        }
    };

    let flat_decode_body = if all_fixed {
        quote! {
            #[inline]
            fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                let v = Self::from_bytes(r.remaining_slice())?;
                r.skip_bytes(<Self as #k::FlatModel>::LEN)?;
                Ok(v)
            }
        }
    } else {
        let dec = fs.list.iter().map(|f| decode_field(&k, f));
        quote! {
            #[inline]
            fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                #(#dec)*
                #(#decode_checks)*
                let __model = #construct;
                #(#hooks_decode)*
                Ok(__model)
            }
        }
    };

    let tests = flat_tests(model, ident, &k, all_fixed)?;

    Ok(quote! {
        impl #k::FlatEncode for #ident {
            #flat_encode_body
        }

        impl #k::FlatDecode for #ident {
            const COMPLETE: bool = true;
            #flat_decode_body
        }

        #len_const
        #fixed_flat_impl
        #to_bytes_impl
        #from_bytes_impl
        #markers
        #tests
    })
}

fn const_write_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let member = &f.member;
    let ty = &f.ty;
    quote! {
        {
            const W: usize = <#ty as #k::FlatModel>::LEN;
            <#ty as #k::FixedFlat<W>>::encode_fixed(&self.#member, #k::write_array::<W>(&mut b, off));
            off += W;
        }
    }
}

fn const_read_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let id = &f.binder;
    let ty = &f.ty;
    quote! {
        let #id: #ty = {
            const W: usize = <#ty as #k::FlatModel>::LEN;
            let v = <#ty as #k::FixedFlat<W>>::decode_fixed(#k::read_array::<W>(bytes, off))?;
            off += W;
            v
        };
    }
}

fn flat_field_markers(input: &DeriveInput, fs: &FieldSet, k: &TokenStream2) -> TokenStream2 {
    let vis = &input.vis;
    let ident = &input.ident;
    let mod_id = marker_mod_ident(ident);
    let items = fs.list.iter().enumerate().map(|(i, f)| {
        let id = &f.binder;
        let ty = f.ty;
        let prev: Vec<TokenStream2> = fs.list.iter().take(i).filter(|p| is_fixed(p)).map(|p| {
            let pty = p.ty;
            quote!(<#pty as #k::FlatModel>::LEN)
        }).collect();
        let offset = quote!(0usize #(+ #prev)*);
        let len_expr = if is_rest(f) {
            quote!(0usize)
        } else {
            quote!(<#ty as #k::FlatModel>::LEN)
        };
        let dec = decode_field_expr(k, f);
        let dec_fn = if is_rest(f) {
            quote! {
                fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<#ty> {
                    let start = r.position();
                    let n = r.remaining();
                    let owner = r.owner().clone();
                    r.skip_bytes(n)?;
                    Ok(owner.slice(start..start + n))
                }
            }
        } else {
            quote! {
                fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<#ty> {
                    #dec.map_err(|e| e.in_field(stringify!(#k), stringify!(#id)))
                }
            }
        };
        let enc = encode_field_value(k, f);
        let enc_fn = if is_rest(f) {
            quote! {
                fn flat_encode(value: &#ty, w: &mut #k::Writer) -> #k::WireResult<()> {
                    <#ty as #k::FlatEncode>::flat_encode(value, w)
                }
            }
        } else {
            quote! {
                fn flat_encode(value: &#ty, w: &mut #k::Writer) -> #k::WireResult<()> {
                    #enc
                    Ok(())
                }
            }
        };
        quote! {
            #[allow(non_camel_case_types)]
            pub struct #id;
            impl #k::FlatSourceField for #id {
                const POS: usize = #i;
                const OFFSET: usize = #offset;
                const LEN: usize = #len_expr;
                type Ty = #ty;
                #[inline(always)]
                #dec_fn
                #[inline]
                #enc_fn
            }
        }
    });
    let total_terms = fs.list.iter().filter(|f| is_fixed(f)).map(|f| {
        let ty = f.ty;
        quote!(<#ty as #k::FlatModel>::LEN)
    });
    quote! {
        #[doc(hidden)]
        #[allow(non_snake_case, dead_code, unused_imports)]
        #vis mod #mod_id {
            use super::*;
            pub const TOTAL_FLAT_LEN: usize = 0usize #(+ #total_terms)*;
            #(#items)*
        }
    }
}

fn encode_field_value(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let ty = &f.ty;
    let s = quote::quote!(#ty).to_string().replace(' ', "");
    match s.as_str() {
        "u8" => quote!(w.write_u8_flat(*value);),
        "i8" => quote!(w.write_i8_flat(*value);),
        "u16" => quote!(w.write_u16_flat(*value);),
        "i16" => quote!(w.write_i16_flat(*value);),
        "u32" => quote!(w.write_u32_flat(*value);),
        "i32" => quote!(w.write_i32_flat(*value);),
        "u64" => quote!(w.write_u64_flat(*value);),
        "i64" => quote!(w.write_i64_flat(*value);),
        "bool" => quote!(w.write_bool_flat(*value);),
        "f32" => quote!(w.write_f32_flat(*value);),
        "f64" => quote!(w.write_f64_flat(*value);),
        _ => quote!(<#ty as #k::FlatEncode>::flat_encode(value, w)?;),
    }
}

fn encode_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let member = &f.member;
    let ty = &f.ty;
    let s = quote::quote!(#ty).to_string().replace(' ', "");
    match s.as_str() {
        "u8" => quote!(w.write_u8_flat(self.#member);),
        "i8" => quote!(w.write_i8_flat(self.#member as i8);),
        "u16" => quote!(w.write_u16_flat(self.#member);),
        "i16" => quote!(w.write_i16_flat(self.#member);),
        "u32" => quote!(w.write_u32_flat(self.#member);),
        "i32" => quote!(w.write_i32_flat(self.#member);),
        "u64" => quote!(w.write_u64_flat(self.#member);),
        "i64" => quote!(w.write_i64_flat(self.#member);),
        "bool" => quote!(w.write_bool_flat(self.#member);),
        "f32" => quote!(w.write_f32_flat(self.#member);),
        "f64" => quote!(w.write_f64_flat(self.#member);),
        _ => quote!(<#ty as #k::FlatEncode>::flat_encode(&self.#member, w)?;),
    }
}

fn decode_field_expr(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let ty = &f.ty;
    let s = quote::quote!(#ty).to_string().replace(' ', "");
    match s.as_str() {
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
    }
}

fn decode_field(k: &TokenStream2, f: &crate::fields::Field<'_>) -> TokenStream2 {
    let id = &f.binder;
    let ty = &f.ty;
    let read = decode_field_expr(k, f);
    quote! { let #id: #ty = #read?; }
}

fn flat_tests(
    model: &ModelAttrs,
    ident: &syn::Ident,
    k: &TokenStream2,
    all_fixed: bool,
) -> syn::Result<TokenStream2> {
    let mut specs: Vec<(TokenStream2, &syn::Path)> = Vec::new();
    if let Some(cases) = &model.test_cases {
        specs.push((quote!(#ident), cases));
    }
    for t in &model.tests {
        let (Some(ty), Some(cases)) = (&t.ty, &t.cases) else {
            return Err(Error::new(
                ident.span(),
                "flat model tests use `test_cases = path` or `test(ty = Type, cases = path)`",
            ));
        };
        specs.push((quote!(#ty), cases));
    }

    let mut out = Vec::new();
    for (i, (ty_ts, cases)) in specs.into_iter().enumerate() {
        let mod_name = quote::format_ident!("__flat_tests_{}_{}", to_snake(&ident.to_string()), i);

        let fixed_checks = if all_fixed {
            quote! {
                let arr = item.to_bytes();
                assert_eq!(arr.len(), <#ty_ts as #k::FlatModel>::LEN);
                let arr_bytes = #k::bytes::Bytes::copy_from_slice(&arr);
                let mut r_arr = #k::Reader::new(&arr_bytes);
                let back_arr = <#ty_ts as #k::FlatDecode>::flat_decode(&mut r_arr).expect("flat decode from array");
                assert_eq!(back_arr, item, "flat array roundtrip mismatch");

                let back_slice = <#ty_ts>::from_bytes(&arr).expect("from_bytes");
                assert_eq!(back_slice, item, "from_bytes roundtrip mismatch");

                for cut in 0..arr.len() {
                    assert!(
                        <#ty_ts>::from_bytes(&arr[..cut]).is_err(),
                        "from_bytes must reject truncation at {cut}"
                    );
                }
            }
        } else {
            quote! {}
        };

        out.push(quote! {
            #[cfg(test)]
            #[allow(non_snake_case, unused_imports)]
            mod #mod_name {
                use super::*;

                fn __cases() -> ::std::vec::Vec<#ty_ts> {
                    let v: ::std::vec::Vec<#ty_ts> = ::core::iter::IntoIterator::into_iter(#cases()).collect();
                    assert!(!v.is_empty(), "test_cases returned empty vec");
                    v
                }

                #[test]
                fn flat_roundtrip_and_truncation() {
                    for item in __cases() {
                        let mut w = #k::Writer::new();
                        <#ty_ts as #k::FlatEncode>::flat_encode(&item, &mut w).expect("flat_encode");
                        let bytes = w.into_bytes();

                        let mut r = #k::Reader::new(&bytes);
                        let back = <#ty_ts as #k::FlatDecode>::flat_decode(&mut r).expect("flat_decode");
                        r.finish().expect("trailing bytes after flat_decode");
                        assert_eq!(back, item, "flat Writer/Reader roundtrip mismatch");

                        #fixed_checks
                    }
                }
            }
        });
    }

    Ok(quote!(#(#out)*))
}

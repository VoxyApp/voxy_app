//! `#[derive(Codec)]` для структур.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{parse_quote, spanned::Spanned, DataStruct, DeriveInput, Error, Ident, Path, Result};

use crate::attrs::{FieldAttrs, ModelAttrs};
use crate::common::{krate, marker_mod_ident, mentions_param, to_snake};
use crate::fields::{constraint_expr, FieldSet};
use crate::{flat, flat_projection, hooks, projection, tests_gen, view};

pub fn expand(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    if model.of.is_some() {
        if model.gen_flat && model.gen_mp {
            return Err(Error::new(
                input.span(),
                "projection (`of = ...`) cannot combine `mp` and `flat` on the same type",
            ));
        }
        if model.gen_flat {
            return flat_projection::expand(input, model, data);
        }
        return projection::expand(input, model, data);
    }

    let any_input = data.fields.iter().any(|f| FieldAttrs::parse(f).map(|a| a.input.is_some()).unwrap_or(false));
    if any_input {
        return view::expand(input, model, data);
    }

    let mut out = TokenStream2::new();
    if model.gen_mp {
        if model.transparent {
            out.extend(transparent(input, model, data)?);
        } else {
            out.extend(regular(input, model, data)?);
        }
    }
    if model.gen_flat {
        out.extend(flat::expand_struct(input, model, data)?);
    }
    Ok(out)
}

fn regular(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    let ident = &input.ident;
    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));
    let version = model.version;
    let k = krate(model);
    let params: Vec<Ident> = input.generics.type_params().map(|p| p.ident.clone()).collect();
    let generic = !params.is_empty();
    let fs = FieldSet::parse(&data.fields, &params, true)?;
    let total = fs.total();
    let ctx_ty = model.context.as_ref();
    if generic && ctx_ty.is_some() {
        return Err(Error::new(input.generics.span(), "`context` is not supported on generic models"));
    }

    let hooks_encode = hooks::calls(&k, &label, &model.hooks, false, Some(&fs), ctx_ty.is_some())?;
    let hooks_decode = hooks::calls(&k, &label, &model.hooks, true, Some(&fs), ctx_ty.is_some())?;

    // ---- encode ----
    let self_acc = |f: &crate::fields::Field| {
        let m = &f.member;
        quote!(&self.#m)
    };
    let checks = fs.encode_checks(&k, &label, &self_acc);
    let enc_fields = fs.encode_fields(&k, &label, &self_acc);
    let total_u32 = total as u32;

    // ---- decode ----
    let nf = quote!(n);
    let at = quote!(start);
    let (arity_before, arity_after) = fs.arity(&k, &label, &nf, &at, model.ignore_extra);
    let dec_fields = fs.decode_fields(&k, &label, &nf);
    let ctor = fs.construct(quote!(Self));
    let decode_body = quote! {
        let start = r.position();
        r.descend().map_err(|e| e.in_model(#label))?;
        let n = r.read_array_len().map_err(|e| e.in_model(#label))? as usize;
        #arity_before
        #dec_fields
        #arity_after
        r.ascend();
        let __model = #ctor;
        #(#hooks_decode)*
        Ok(__model)
    };

    // ---- generics / bounds ----
    let key_ty = fs.key_ty();
    let payload_param: Option<Ident> = fs.payload.and_then(|(pidx, _, _)| {
        let ty = fs.list[pidx].ty;
        let p: Path = syn::parse2(quote!(#ty)).ok()?;
        p.get_ident().filter(|i| params.contains(i)).cloned()
    });
    let bound = |plain: syn::TypePath| {
        let mut g = input.generics.clone();
        for tp in g.type_params_mut() {
            if payload_param.as_ref() == Some(&tp.ident) {
                if let Some(key) = &key_ty {
                    tp.bounds.push(parse_quote!(#k::Dispatch<#key>));
                }
            } else {
                tp.bounds.push(syn::TypeParamBound::Trait(syn::TraitBound {
                    paren_token: None,
                    modifier: syn::TraitBoundModifier::None,
                    lifetimes: None,
                    path: plain.path.clone(),
                }));
            }
        }
        g
    };
    let enc_g = bound(parse_quote!(#k::WireEncode));
    let dec_g = bound(parse_quote!(#k::WireDecode));
    let (plain_impl, ty_g, plain_where) = input.generics.split_for_impl();
    let (enc_impl, _, enc_where) = enc_g.split_for_impl();
    let (dec_impl, _, dec_where) = dec_g.split_for_impl();

    let decode_impls = match ctx_ty {
        None => quote! {
            impl #dec_impl #ident #ty_g #dec_where {
                /// Строгое декодирование: весь вход — ровно одно значение.
                #[inline]
                pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                    #k::decode(bytes)
                }
            }

            impl #dec_impl #k::WireDecode for #ident #ty_g #dec_where {
                #[inline(always)]
                fn decode_wire(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                    #decode_body
                }
            }
        },
        Some(ctx) => quote! {
            impl #ident {
                /// Декодирование с внешним контекстом (обхода без контекста нет).
                #[inline]
                pub fn decode_with_context(bytes: #k::bytes::Bytes, ctx: &#ctx) -> #k::WireResult<Self> {
                    #k::decode_with_context(bytes, ctx)
                }
            }

            impl #k::WireDecodeCtx<#ctx> for #ident {
                fn decode_wire_ctx(r: &mut #k::Reader<'_>, __ctx: &#ctx) -> #k::WireResult<Self> {
                    #decode_body
                }
            }
        },
    };

    let markers = field_markers(input, &fs, &k, generic);
    let schema_fields = fs.schema_fields(&k);

    // ---- tests ----
    let mut tests = Vec::new();
    if ctx_ty.is_none() {
        if generic {
            for (i, t) in model.tests.iter().enumerate() {
                let Some(ty) = &t.ty else {
                    return Err(Error::new(ident.span(), "generic models use `test(ty = .., cases = ..)`"));
                };
                tests.push(tests_gen::module(
                    &k,
                    &tests_gen::Target {
                        ty: quote!(#ty),
                        id: format!("{}_{}", to_snake(&ident.to_string()), i),
                        label: label.clone(),
                        cases: t.cases.as_ref(),
                        arity: Some(total),
                        golden: None,
                    },
                ));
            }
        } else {
            tests.push(tests_gen::module(
                &k,
                &tests_gen::Target {
                    ty: quote!(#ident),
                    id: to_snake(&ident.to_string()),
                    label: label.clone(),
                    cases: model.test_cases.as_ref(),
                    arity: Some(total),
                    golden: model.golden.as_ref(),
                },
            ));
        }
    }

    Ok(quote! {
        impl #enc_impl #ident #ty_g #enc_where {
            /// Кодирует модель в новый `Bytes`.
            #[inline]
            pub fn encode_to_bytes(&self) -> #k::WireResult<#k::bytes::Bytes> {
                #k::encode(self)
            }

            /// Дописывает модель в буфер вызывающего (без очистки и без rollback при ошибке).
            #[inline]
            pub fn encode_into(&self, buf: &mut #k::bytes::BytesMut) -> #k::WireResult<()> {
                #k::encode_into(self, buf)
            }
        }

        impl #enc_impl #k::WireEncode for #ident #ty_g #enc_where {
            #[inline]
            fn encode_wire(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                #checks
                #(#hooks_encode)*
                w.write_array_len(#total_u32);
                #enc_fields
                Ok(())
            }
        }

        #decode_impls

        impl #plain_impl #k::WireModel for #ident #ty_g #plain_where {
            const SCHEMA: #k::Schema = #k::Schema {
                name: #label,
                version: #version,
                fields: #schema_fields,
                variants: &[],
            };
        }

        #markers
        #(#tests)*
    })
}

/// Модуль-описание схемы источника: позиции, типы, декодеры и энкодеры полей.
/// Проекции ссылаются на него через компилятор; поля, чей тип зависит от
/// generic-параметра (или с `payload(..)`), несут только позицию.
fn field_markers(input: &DeriveInput, fs: &FieldSet, k: &TokenStream2, generic: bool) -> TokenStream2 {
    let vis = &input.vis;
    let ident = &input.ident;
    let mod_id = marker_mod_ident(ident);
    let params: Vec<Ident> = input.generics.type_params().map(|p| p.ident.clone()).collect();
    let total = fs.total();
    let named = matches!(fs.style, crate::fields::Style::Named);
    if !named {
        return TokenStream2::new();
    }
    let items = fs.list.iter().enumerate().map(|(i, f)| {
        let id = &f.binder;
        let ty = f.ty;
        let opaque = f.attrs.payload.is_some() || mentions_param(quote!(#ty), &params);
        if opaque {
            return quote! {
                #[allow(non_camel_case_types)]
                pub struct #id;
                impl #k::SourceField for #id {
                    const POS: usize = #i;
                    type Ty = ();
                    #[inline(always)]
                    fn decode(r: &mut #k::Reader<'_>) -> #k::WireResult<()> {
                        r.skip_value()
                    }
                    fn encode(_: &(), _: &mut #k::Writer) -> #k::WireResult<()> {
                        Err(#k::WireError::new(
                            #k::WireErrorKind::Custom("generic field cannot be encoded through a projection"),
                            0,
                        ))
                    }
                }
            };
        }
        let read = match &f.attrs.with {
            Some(c) => quote!(<#c as #k::FieldCodec<#ty>>::decode(r)),
            None => quote!(<#ty as #k::WireDecode>::decode_wire(r)),
        };
        let write = match &f.attrs.with {
            Some(c) => quote!(<#c as #k::FieldCodec<#ty>>::encode(v, w)),
            None => quote!(<#ty as #k::WireEncode>::encode_wire(v, w)),
        };
        let chk = if generic {
            None
        } else {
            constraint_expr(f, k, quote!(&__v))
                .map(|c| quote!(#c.map_err(|kind| #k::WireError::new(kind, r.position()))?;))
        };
        quote! {
            #[allow(non_camel_case_types)]
            pub struct #id;
            impl #k::SourceField for #id {
                const POS: usize = #i;
                type Ty = #ty;
                #[inline(always)]
                fn decode(r: &mut #k::Reader<'_>) -> #k::WireResult<#ty> {
                    let __v: #ty = #read?;
                    #chk
                    Ok(__v)
                }
                #[inline]
                fn encode(v: &#ty, w: &mut #k::Writer) -> #k::WireResult<()> {
                    #write
                }
            }
        }
    });
    quote! {
        #[doc(hidden)]
        #[allow(non_snake_case, dead_code, unused_imports)]
        #vis mod #mod_id {
            use super::*;
            pub const TOTAL: usize = #total;
            #(#items)*
        }
    }
}

/// `transparent`: единственное поле кодируется само по себе (newtype), без массива.
/// Так serde пишет `struct Ssrc(u32)`; поле сохраняет свои `with`/ограничения.
fn transparent(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    let ident = &input.ident;
    if !input.generics.params.is_empty() {
        return Err(Error::new(input.generics.span(), "`transparent` models cannot be generic"));
    }
    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));
    let version = model.version;
    let k = krate(model);
    let fs = FieldSet::parse(&data.fields, &[], false)?;
    if fs.total() != 1 || fs.required != 1 {
        return Err(Error::new(ident.span(), "`transparent` needs exactly one required field"));
    }
    if !model.hooks.is_empty() || model.context.is_some() {
        return Err(Error::new(ident.span(), "`transparent` models support no hooks or context"));
    }
    let acc = |f: &crate::fields::Field| {
        let m = &f.member;
        quote!(&self.#m)
    };
    let checks = fs.encode_checks(&k, &label, &acc);
    let enc = fs.encode_fields(&k, &label, &acc);
    let dec = fs.decode_fields(&k, &label, &quote!(1usize));
    let ctor = fs.construct(quote!(Self));
    let schema_fields = fs.schema_fields(&k);
    let tests = tests_gen::module(
        &k,
        &tests_gen::Target {
            ty: quote!(#ident),
            id: to_snake(&ident.to_string()),
            label: label.clone(),
            cases: model.test_cases.as_ref(),
            arity: None,
            golden: model.golden.as_ref(),
        },
    );
    Ok(quote! {
        impl #ident {
            #[inline]
            pub fn encode_to_bytes(&self) -> #k::WireResult<#k::bytes::Bytes> {
                #k::encode(self)
            }

            #[inline]
            pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                #k::decode(bytes)
            }
        }

        impl #k::WireEncode for #ident {
            #[inline]
            fn encode_wire(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                #checks
                #enc
                Ok(())
            }
        }

        impl #k::WireDecode for #ident {
            #[inline]
            fn decode_wire(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                #dec
                Ok(#ctor)
            }
        }

        impl #k::WireModel for #ident {
            const SCHEMA: #k::Schema = #k::Schema {
                name: #label,
                version: #version,
                fields: #schema_fields,
                variants: &[],
            };
        }

        #tests
    })
}

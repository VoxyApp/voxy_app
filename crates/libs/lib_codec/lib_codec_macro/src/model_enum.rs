//! `#[derive(Codec)]` для enum.
//!
//! Разбор enum не имеет своей логики полей: каждый вариант — это обычный `FieldSet`
//! (unit / tuple / struct), тот же, что у структуры, со всеми теми же атрибутами
//! полей. Enum выбирает вариант (по дискриминанту, тегу или имени) и делегирует тело.

use proc_macro2::{Literal, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::{spanned::Spanned, DataEnum, DeriveInput, Error, Expr, Ident, Result};

use crate::attrs::{Disc, ModelAttrs, Repr, VariantAttrs};
use crate::common::{krate, to_snake};
use crate::fields::{FieldSet, Style};
use crate::{hooks, tests_gen};

struct Variant<'a> {
    ident: &'a Ident,
    name: String,
    /// Подпись в ошибках: `<модель>::<Вариант>`.
    label: String,
    fs: FieldSet<'a>,
    tag: Option<u64>,
    key: Option<Expr>,
    disc: Option<&'a Expr>,
}

pub fn expand(input: &DeriveInput, model: &ModelAttrs, data: &DataEnum) -> Result<TokenStream2> {
    let ident = &input.ident;
    if !input.generics.params.is_empty() {
        return Err(Error::new(input.generics.span(), "Codec: generic enums are not supported"));
    }
    let Some(repr) = model.enum_repr else {
        return Err(Error::new(
            ident.span(),
            "Codec enums need `enum_repr = EnumRepr::Integer | TaggedArray | NameMap`",
        ));
    };
    let k = krate(model);
    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));

    let mut variants = Vec::new();
    for v in &data.variants {
        let va = VariantAttrs::parse(v)?;
        variants.push(Variant {
            ident: &v.ident,
            name: va.rename.clone().unwrap_or_else(|| v.ident.to_string()),
            label: format!("{}::{}", label, v.ident),
            fs: FieldSet::parse(&v.fields, &[], false)?,
            tag: va.tag,
            key: va.key,
            disc: v.discriminant.as_ref().map(|(_, e)| e),
        });
    }
    if variants.is_empty() {
        return Err(Error::new(ident.span(), "Codec: empty enums cannot be encoded"));
    }

    if repr == Repr::Dispatched {
        return dispatched(model, ident, &variants, &k, &label);
    }

    let mut out = TokenStream2::new();
    if model.gen_mp {
        let (encode_arms, decode_value, consts, schema_variants) = match repr {
            Repr::Integer => integer(model, ident, &variants, &k)?,
            Repr::TaggedArray => tagged_array(model, &variants, &k, &label)?,
            Repr::NameMap => name_map(model, &variants, &k, &label)?,
            Repr::Dispatched => unreachable!("handled above"),
        };

        let ctx_ty = model.context.as_ref();
        let hooks_encode = hooks::calls(&k, &label, &model.hooks, false, None, ctx_ty.is_some())?;
        let hooks_decode = hooks::calls(&k, &label, &model.hooks, true, None, ctx_ty.is_some())?;
        let version = model.version;

        let decode_body = quote! {
            let at = r.position();
            let __model: Self = { #decode_value };
            #(#hooks_decode)*
            Ok(__model)
        };
    let decode_impls = match ctx_ty {
        None => quote! {
            impl #ident {
                #[inline]
                pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                    #k::decode(bytes)
                }
            }
            impl #k::WireDecode for #ident {
                fn decode_wire(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                    #decode_body
                }
            }
        },
        Some(ctx) => quote! {
            impl #ident {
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

    let tests = if ctx_ty.is_none() {
        tests_gen::module(
            &k,
            &tests_gen::Target {
                ty: quote!(#ident),
                id: to_snake(&ident.to_string()),
                label: label.clone(),
                cases: model.test_cases.as_ref(),
                arity: None,
                golden: model.golden.as_ref(),
            },
        )
    } else {
        TokenStream2::new()
    };

        out.extend(quote! {
            #consts

            impl #ident {
                #[inline]
                pub fn encode_to_bytes(&self) -> #k::WireResult<#k::bytes::Bytes> {
                    #k::encode(self)
                }

                #[inline]
                pub fn encode_into(&self, buf: &mut #k::bytes::BytesMut) -> #k::WireResult<()> {
                    #k::encode_into(self, buf)
                }
            }

            impl #k::WireEncode for #ident {
                fn encode_wire(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                    #(#hooks_encode)*
                    match self { #(#encode_arms)* }
                }
            }

            #decode_impls

            impl #k::WireModel for #ident {
                const SCHEMA: #k::Schema = #k::Schema {
                    name: #label,
                    version: #version,
                    fields: &[],
                    variants: &[ #(#schema_variants),* ],
                };
            }

            #tests
        })
    }
    if model.gen_flat {
        out.extend(expand_flat_enum(input, model, &variants, repr, &k)?);
    }
    Ok(out)
}

fn expand_flat_enum(
    input: &DeriveInput,
    model: &ModelAttrs,
    variants: &[Variant<'_>],
    repr: Repr,
    k: &TokenStream2,
) -> Result<TokenStream2> {
    let ident = &input.ident;
    if repr != Repr::Integer {
        return Err(Error::new(ident.span(), "Codec flat enums currently require `enum_repr = EnumRepr::Integer`"));
    }
    let Some(disc) = model.discriminant else {
        return Err(Error::new(ident.span(), "Codec flat integer enum requires `discriminant = Discriminant::U8..U64 | I8..I64`"));
    };
    for v in variants {
        if v.fs.total() != 0 {
            return Err(Error::new(v.ident.span(), "Codec flat integer enum variants cannot carry fields"));
        }
    }

    let (disc_ty, width): (TokenStream2, usize) = match disc {
        Disc::U8 => (quote!(u8), 1),
        Disc::U16 => (quote!(u16), 2),
        Disc::U32 => (quote!(u32), 4),
        Disc::U64 => (quote!(u64), 8),
        Disc::I8 => (quote!(i8), 1),
        Disc::I16 => (quote!(i16), 2),
        Disc::I32 => (quote!(i32), 4),
        Disc::I64 => (quote!(i64), 8),
    };

    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));
    let hooks_encode = hooks::calls(k, &label, &model.hooks, false, None, false)?;
    let hooks_decode = hooks::calls(k, &label, &model.hooks, true, None, false)?;

    let tests = flat_enum_tests(model, ident, width, k)?;

    let to_arms = variants.iter().map(|v| {
        let v_id = v.ident;
        let val = v.disc.as_ref().expect("flat integer enum variant must have explicit discriminant");
        quote!(Self::#v_id => (#val) as #disc_ty,)
    });
    let from_arms = variants.iter().map(|v| {
        let v_id = v.ident;
        let val = v.disc.as_ref().expect("flat integer enum variant must have explicit discriminant");
        quote!(x if x == ((#val) as #disc_ty) => Ok(Self::#v_id),)
    });

    Ok(quote! {
        impl #ident {
            #[inline]
            pub fn to_bytes(&self) -> [u8; #width] {
                #(#hooks_encode)*
                let raw: #disc_ty = match self { #(#to_arms)* };
                raw.to_le_bytes()
            }

            #[inline]
            pub fn from_bytes(bytes: &[u8]) -> #k::WireResult<Self> {
                if bytes.len() < #width {
                    return Err(#k::WireError::new(#k::WireErrorKind::UnexpectedEof, 0));
                }
                let raw = #disc_ty::from_le_bytes(*#k::read_array::<#width>(bytes, 0));
                let __model = match raw {
                    #(#from_arms)*
                    _ => return Err(#k::WireError::new(
                        #k::WireErrorKind::UnknownVariant { enum_name: #label, tag: raw as i64 },
                        0,
                    )),
                };
                #(#hooks_decode)*
                Ok(__model)
            }
        }

        impl #k::FlatModel for #ident {
            const LEN: usize = #width;
        }

        impl #k::FixedFlat<#width> for #ident {
            #[inline(always)]
            fn encode_fixed(&self, dst: &mut [u8; #width]) { *dst = self.to_bytes(); }
            #[inline(always)]
            fn decode_fixed(src: &[u8; #width]) -> #k::WireResult<Self> { Self::from_bytes(src.as_slice()) }
        }

        impl #k::FlatEncode for #ident {
            #[inline]
            fn flat_encode(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                w.write_raw_value(&self.to_bytes());
                Ok(())
            }
        }

        impl #k::FlatDecode for #ident {
            const COMPLETE: bool = true;
            #[inline]
            fn flat_decode(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                let v = Self::from_bytes(r.remaining_slice())?;
                r.skip_bytes(#width)?;
                Ok(v)
            }
        }

        #tests
    })
}

fn flat_enum_tests(
    model: &ModelAttrs,
    ident: &syn::Ident,
    width: usize,
    k: &TokenStream2,
) -> Result<TokenStream2> {
    let Some(cases) = &model.test_cases else {
        return Ok(TokenStream2::new());
    };
    let mod_name = quote::format_ident!("__flat_enum_tests_{}", to_snake(&ident.to_string()));
    Ok(quote! {
        #[cfg(test)]
        #[allow(non_snake_case, unused_imports)]
        mod #mod_name {
            use super::*;

            #[test]
            fn flat_enum_roundtrip_and_truncation() {
                let items: ::std::vec::Vec<#ident> = ::core::iter::IntoIterator::into_iter(#cases()).collect();
                assert!(!items.is_empty(), "test_cases returned empty vec");

                for item in items {
                    let arr = item.to_bytes();
                    assert_eq!(arr.len(), #width);
                    let back = #ident::from_bytes(&arr).expect("flat enum from_bytes");
                    assert_eq!(back, item);

                    let mut w = #k::Writer::new();
                    <#ident as #k::FlatEncode>::flat_encode(&item, &mut w).expect("flat enum encode");
                    let bytes = w.into_bytes();
                    let mut r = #k::Reader::new(&bytes);
                    let back_wire = <#ident as #k::FlatDecode>::flat_decode(&mut r).expect("flat enum decode");
                    r.finish().expect("trailing bytes");
                    assert_eq!(back_wire, item);

                    for cut in 0..#width {
                        assert!(#ident::from_bytes(&arr[..cut]).is_err());
                    }
                }
            }
        }
    })
}

type Parts = (Vec<TokenStream2>, TokenStream2, TokenStream2, Vec<TokenStream2>);

/// Ссылка на поле в арме `match self`: переменная уже `&Ty` (режим связывания по ссылке).
fn by_ref(f: &crate::fields::Field) -> TokenStream2 {
    let b = &f.binder;
    quote!(#b)
}

// ---------------------------------------------------------------------------------------------
// EnumRepr::Integer — число (минимальная форма), только unit-варианты с явными дискриминантами.
// ---------------------------------------------------------------------------------------------
fn integer(model: &ModelAttrs, ident: &Ident, vs: &[Variant], k: &TokenStream2) -> Result<Parts> {
    let disc = model.discriminant.unwrap_or(Disc::U64);
    let dty = disc.ty();
    let signed = disc.signed();
    let mut const_items = Vec::new();
    let mut names = Vec::new();
    for v in vs {
        if v.fs.style != Style::Unit {
            return Err(Error::new(v.ident.span(), "EnumRepr::Integer supports only unit variants"));
        }
        let Some(expr) = v.disc else {
            return Err(Error::new(v.ident.span(), "EnumRepr::Integer needs an explicit `= value` on every variant"));
        };
        let c = format_ident!("__MP_D_{}", v.ident);
        const_items.push(quote!(#[doc(hidden)] #[allow(dead_code, non_upper_case_globals)] pub(crate) const #c: #dty = #expr;));
        names.push(c);
    }
    let n = names.len();
    let consts = quote! {
        impl #ident { #(#const_items)* }
        const _: () = {
            let d: [i128; #n] = [ #( #ident::#names as i128 ),* ];
            let mut i = 0;
            while i < #n {
                let mut j = i + 1;
                while j < #n {
                    assert!(d[i] != d[j], "duplicate enum discriminant");
                    j += 1;
                }
                i += 1;
            }
        };
    };
    let enc: Vec<_> = vs
        .iter()
        .zip(&names)
        .map(|(v, c)| {
            let vi = v.ident;
            if signed {
                quote!(Self::#vi => { w.write_i64(Self::#c as i64); Ok(()) })
            } else {
                quote!(Self::#vi => { w.write_u64(Self::#c as u64); Ok(()) })
            }
        })
        .collect();
    let read = if signed { quote!(r.read_i64()) } else { quote!(r.read_u64()) };
    let cmp_ty = if signed { quote!(i64) } else { quote!(u64) };
    let arms = vs.iter().zip(&names).map(|(v, c)| {
        let vi = v.ident;
        quote!(if __v == Self::#c as #cmp_ty { Self::#vi } else)
    });
    let label = model.name.clone().unwrap_or_else(|| to_snake(&ident.to_string()));
    let dec = quote! {
        let __v = #read.map_err(|e| e.in_model(#label))?;
        #(#arms)* {
            return Err(#k::WireError::new(#k::WireErrorKind::UnknownDiscriminant(__v as u64), at).in_model(#label));
        }
    };
    let schema = vs
        .iter()
        .zip(&names)
        .map(|(v, c)| {
            let name = &v.name;
            quote!(#k::VariantSchema { name: #name, tag: Some(#ident::#c as i64), fields: &[] })
        })
        .collect();
    Ok((enc, dec, consts, schema))
}

// ---------------------------------------------------------------------------------------------
// EnumRepr::TaggedArray — `[tag, поля...]`; tag — `#[messagepack(tag = N)]`.
// ---------------------------------------------------------------------------------------------
fn tagged_array(model: &ModelAttrs, vs: &[Variant], k: &TokenStream2, label: &str) -> Result<Parts> {
    let mut tags = Vec::new();
    for v in vs {
        let Some(t) = v.tag else {
            return Err(Error::new(v.ident.span(), "EnumRepr::TaggedArray needs `#[messagepack(tag = N)]` on every variant"));
        };
        tags.push(t);
    }
    let n = tags.len();
    let consts = quote! {
        const _: () = {
            let t: [u64; #n] = [ #(#tags),* ];
            let mut i = 0;
            while i < #n {
                let mut j = i + 1;
                while j < #n {
                    assert!(t[i] != t[j], "duplicate variant tag");
                    j += 1;
                }
                i += 1;
            }
        };
    };

    let mut enc = Vec::new();
    let mut dec_arms = Vec::new();
    let mut schema = Vec::new();
    for (v, tag) in vs.iter().zip(&tags) {
        let vl = &v.label;
        let vi = v.ident;
        let pattern = v.fs.construct(quote!(Self::#vi));
        let checks = v.fs.encode_checks(k, vl, &by_ref);
        let fields = v.fs.encode_fields(k, vl, &by_ref);
        let count = 1 + v.fs.total();
        let count_u32 = count as u32;
        enc.push(quote! {
            #pattern => {
                #checks
                w.write_array_len(#count_u32);
                w.write_u64(#tag);
                #fields
                Ok(())
            }
        });

        let nf = quote!(nf);
        let at = quote!(at);
        let (before, after) = v.fs.arity(k, vl, &nf, &at, model.ignore_extra);
        let dec_fields = v.fs.decode_fields(k, vl, &nf);
        let ctor = v.fs.construct(quote!(Self::#vi));
        let lit = Literal::u64_suffixed(*tag);
        dec_arms.push(quote! {
            #lit => {
                #before
                #dec_fields
                #after
                #ctor
            }
        });
        let name = &v.name;
        let fs = v.fs.schema_fields(k);
        let tag_i = *tag as i64;
        schema.push(quote!(#k::VariantSchema { name: #name, tag: Some(#tag_i), fields: #fs }));
    }
    let dec = quote! {
        r.descend().map_err(|e| e.in_model(#label))?;
        let n = r.read_array_len().map_err(|e| e.in_model(#label))? as usize;
        if n == 0 {
            return Err(#k::WireError::new(
                #k::WireErrorKind::LengthMismatch { expected: 1, found: 0 }, at,
            ).in_model(#label));
        }
        let __tag = r.read_u64().map_err(|e| e.in_model(#label))?;
        let nf = n - 1;
        let __value = match __tag {
            #(#dec_arms)*
            _ => return Err(#k::WireError::new(#k::WireErrorKind::UnknownDiscriminant(__tag), at).in_model(#label)),
        };
        r.ascend();
        __value
    };
    Ok((enc, dec, consts, schema))
}

// ---------------------------------------------------------------------------------------------
// EnumRepr::NameMap — представление serde по умолчанию (как пишет текущий rmp-serde):
//   unit            → "Имя"
//   newtype         → {"Имя": значение}
//   tuple / struct  → {"Имя": [поля...]}   (тело — обычный массив полей структуры)
// ---------------------------------------------------------------------------------------------
fn name_map(model: &ModelAttrs, vs: &[Variant], k: &TokenStream2, label: &str) -> Result<Parts> {
    let mut enc = Vec::new();
    let mut unit_arms = Vec::new();
    let mut data_arms = Vec::new();
    let mut schema = Vec::new();
    for v in vs {
        let vi = v.ident;
        let name = &v.name;
        let vl = &v.label;
        let pattern = v.fs.construct(quote!(Self::#vi));
        let ctor = v.fs.construct(quote!(Self::#vi));
        let checks = v.fs.encode_checks(k, vl, &by_ref);
        let fields = v.fs.encode_fields(k, vl, &by_ref);
        let newtype = v.fs.style == Style::Unnamed && v.fs.total() == 1 && v.fs.required == 1;
        match v.fs.style {
            Style::Unit => {
                enc.push(quote!(#pattern => { w.write_str(#name); Ok(()) }));
                unit_arms.push(quote!(#name => #ctor,));
            }
            _ if newtype => {
                enc.push(quote! {
                    #pattern => {
                        #checks
                        w.write_map_len(1);
                        w.write_str(#name);
                        #fields
                        Ok(())
                    }
                });
                let dec_fields = v.fs.decode_fields(k, vl, &quote!(1usize));
                data_arms.push(quote!(#name => { #dec_fields #ctor },));
            }
            _ => {
                let total = v.fs.total() as u32;
                enc.push(quote! {
                    #pattern => {
                        #checks
                        w.write_map_len(1);
                        w.write_str(#name);
                        w.write_array_len(#total);
                        #fields
                        Ok(())
                    }
                });
                let (before, after) = v.fs.arity(k, vl, &quote!(n), &quote!(bstart), model.ignore_extra);
                let dec_fields = v.fs.decode_fields(k, vl, &quote!(n));
                data_arms.push(quote! {
                    #name => {
                        let bstart = r.position();
                        r.descend().map_err(|e| e.in_model(#vl))?;
                        let n = r.read_array_len().map_err(|e| e.in_model(#vl))? as usize;
                        #before
                        #dec_fields
                        #after
                        r.ascend();
                        #ctor
                    },
                });
            }
        }
        let fs = v.fs.schema_fields(k);
        schema.push(quote!(#k::VariantSchema { name: #name, tag: None, fields: #fs }));
    }
    let dec = quote! {
        if matches!(r.peek_tag().map_err(|e| e.in_model(#label))?, 0xa0..=0xbf | 0xd9..=0xdb) {
            let __name = r.read_str_ref().map_err(|e| e.in_model(#label))?;
            match __name {
                #(#unit_arms)*
                _ => return Err(#k::WireError::new(#k::WireErrorKind::UnknownVariant, at).in_model(#label)),
            }
        } else {
            r.descend().map_err(|e| e.in_model(#label))?;
            let __n = r.read_map_len().map_err(|e| e.in_model(#label))?;
            if __n != 1 {
                return Err(#k::WireError::new(
                    #k::WireErrorKind::LengthMismatch { expected: 1, found: __n as usize }, at,
                ).in_model(#label));
            }
            let __name = r.read_str_ref().map_err(|e| e.in_model(#label))?;
            let __value = match __name {
                #(#data_arms)*
                _ => return Err(#k::WireError::new(#k::WireErrorKind::UnknownVariant, at).in_model(#label)),
            };
            r.ascend();
            __value
        }
    };
    Ok((enc, dec, TokenStream2::new(), schema))
}

// ---------------------------------------------------------------------------------------------
// EnumRepr::Dispatched — тело без тега (`[поля...]`), вариант выбирает внешний ключ.
// Реализует `Dispatch<Key>`; именно так устроены payload'ы команд и событий конверта.
// ---------------------------------------------------------------------------------------------
fn dispatched(model: &ModelAttrs, ident: &Ident, vs: &[Variant], k: &TokenStream2, label: &str) -> Result<TokenStream2> {
    let Some(key_ty) = &model.dispatch_key else {
        return Err(Error::new(ident.span(), "EnumRepr::Dispatched needs `dispatch_key = Type`"));
    };
    if !model.hooks.is_empty() || model.context.is_some() {
        return Err(Error::new(ident.span(), "EnumRepr::Dispatched supports no hooks or context"));
    }
    let version = model.version;
    let mut key_arms = Vec::new();
    let mut enc_arms = Vec::new();
    let mut dec_blocks = Vec::new();
    let mut schema = Vec::new();
    for v in vs {
        let Some(key) = &v.key else {
            return Err(Error::new(v.ident.span(), "EnumRepr::Dispatched needs `#[messagepack(key = expr)]` on every variant"));
        };
        let vi = v.ident;
        let vl = &v.label;
        let any = match v.fs.style {
            Style::Named => quote!(Self::#vi { .. }),
            Style::Unnamed => quote!(Self::#vi ( .. )),
            Style::Unit => quote!(Self::#vi),
        };
        key_arms.push(quote!(#any => #key,));

        let pattern = v.fs.construct(quote!(Self::#vi));
        let checks = v.fs.encode_checks(k, vl, &by_ref);
        let fields = v.fs.encode_fields(k, vl, &by_ref);
        let total = v.fs.total() as u32;
        enc_arms.push(quote! {
            #pattern => {
                #checks
                w.write_array_len(#total);
                #fields
                Ok(())
            }
        });

        let (before, after) = v.fs.arity(k, vl, &quote!(n), &quote!(at), model.ignore_extra);
        let dec_fields = v.fs.decode_fields(k, vl, &quote!(n));
        let ctor = v.fs.construct(quote!(Self::#vi));
        dec_blocks.push(quote! {
            if __key == #key {
                r.descend().map_err(|e| e.in_model(#vl))?;
                let n = r.read_array_len().map_err(|e| e.in_model(#vl))? as usize;
                #before
                #dec_fields
                #after
                r.ascend();
                return Ok(#ctor);
            }
        });
        let name = &v.name;
        let fs = v.fs.schema_fields(k);
        schema.push(quote!(#k::VariantSchema { name: #name, tag: None, fields: #fs }));
    }
    Ok(quote! {
        impl #k::Dispatch<#key_ty> for #ident {
            #[inline]
            fn key(&self) -> #key_ty {
                match self { #(#key_arms)* }
            }

            fn encode_body(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                match self { #(#enc_arms)* }
            }

            fn decode_body(__key: #key_ty, r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                let at = r.position();
                #(#dec_blocks)*
                Err(#k::WireError::new(#k::WireErrorKind::UnknownVariant, at).in_model(#label))
            }
        }

        impl #k::WireModel for #ident {
            const SCHEMA: #k::Schema = #k::Schema {
                name: #label,
                version: #version,
                fields: &[],
                variants: &[ #(#schema),* ],
            };
        }
    })
}

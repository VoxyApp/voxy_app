//! `#[messagepack(of = Source)]`: проекция схемы-источника по именам полей.
//!
//! * по умолчанию decode-only; порядок объявления не влияет на порядок байт;
//! * prefix-проекция останавливается после последнего выбранного поля, sparse
//!   пропускает невыбранные значения общим `skip_value`;
//! * `raw` — закодированное значение источника целиком, без bin-обёртки;
//! * `encode_as_full` разрешён только для вида со всеми полями источника.

use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::{spanned::Spanned, DataStruct, DeriveInput, Error, Result};

use crate::attrs::{FieldAttrs, ModelAttrs};
use crate::common::{krate, marker_mod_ident, to_snake};

struct DestField<'a> {
    id: &'a syn::Ident,
    ty: &'a syn::Type,
    raw: bool,
}

pub fn expand(input: &DeriveInput, model: &ModelAttrs, data: &DataStruct) -> Result<TokenStream2> {
    let Some(of) = &model.of else {
        return Err(Error::new(input.span(), "internal: projection without `of`"));
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new(input.generics.span(), "projections cannot be generic"));
    }
    if !model.hooks.is_empty() || model.golden.is_some() || model.test_cases.is_some() || model.context.is_some() {
        return Err(Error::new(
            input.span(),
            "projections support only `of`, `name`, `encode_as_full` and `test(source = .., cases = ..)`",
        ));
    }
    let syn::Fields::Named(named) = &data.fields else {
        return Err(Error::new(input.span(), "projections need named fields"));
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
            || a.payload.is_some()
            || a.input.is_some()
        {
            return Err(Error::new(
                f.span(),
                "projection fields inherit codec and constraints from the source; only `raw` is allowed",
            ));
        }
        let ty = &f.ty;
        if a.raw && !quote!(#ty).to_string().replace(' ', "").ends_with("Bytes") {
            return Err(Error::new(f.ty.span(), "`raw` fields must be `Bytes`"));
        }
        let Some(id) = f.ident.as_ref() else {
            return Err(Error::new(f.span(), "projection fields must be named"));
        };
        fields.push(DestField { id, ty, raw: a.raw });
    }
    if fields.is_empty() {
        return Err(Error::new(input.span(), "a projection needs at least one field"));
    }

    let Some(last_seg) = of.segments.last() else {
        return Err(Error::new(of.span(), "invalid `of` path"));
    };
    let mut marker_path = of.clone();
    if let Some(seg) = marker_path.segments.last_mut() {
        seg.ident = marker_mod_ident(&last_seg.ident);
    }
    let src = quote!(#marker_path);
    let n = fields.len();

    let pos: Vec<TokenStream2> = fields
        .iter()
        .map(|f| {
            let id = f.id;
            quote!(<#src::#id as #k::SourceField>::POS)
        })
        .collect();

    // Компилятор сверяет типы: поле проекции == поле источника (кроме raw).
    let type_checks = fields.iter().filter(|f| !f.raw).map(|f| {
        let (id, ty) = (f.id, f.ty);
        quote! {
            const _: () = {
                #[allow(dead_code)]
                fn same_type(x: <#src::#id as #k::SourceField>::Ty) -> #ty { x }
            };
        }
    });
    // Источник выбран дважды — ошибка компиляции.
    let distinct = quote! {
        const _: () = {
            let p: [usize; #n] = [ #(#pos),* ];
            let mut i = 0;
            while i < #n {
                let mut j = i + 1;
                while j < #n {
                    assert!(p[i] != p[j], "a source field is selected twice");
                    j += 1;
                }
                i += 1;
            }
        };
    };
    let last_expr = quote!({ let mut m = 0usize; #( m = #k::const_max(m, #pos); )* m });

    let vars = fields.iter().map(|f| {
        let (id, ty) = (f.id, f.ty);
        quote!(let mut #id: ::core::option::Option<#ty> = ::core::option::Option::None;)
    });
    let read_of = |f: &DestField| {
        let id = f.id;
        if f.raw {
            quote!(r.read_raw_value())
        } else {
            quote!(<#src::#id as #k::SourceField>::decode(r))
        }
    };
    let arms = fields.iter().map(|f| {
        let id = f.id;
        let name = id.to_string();
        let read = read_of(f);
        quote! {
            if pos == <#src::#id as #k::SourceField>::POS {
                #id = ::core::option::Option::Some(#read.map_err(|e| e.in_field(#label, #name))?);
            } else
        }
    });
    let straight = fields.iter().enumerate().map(|(i, f)| {
        let id = f.id;
        let name = id.to_string();
        let gap = if i == 0 {
            let p = &pos[0];
            quote!(#p)
        } else {
            let (p, q) = (&pos[i], &pos[i - 1]);
            quote!(#p.saturating_sub(#q + 1))
        };
        let read = read_of(f);
        quote! {
            {
                let mut gap = #gap;
                while gap > 0 {
                    r.skip_value().map_err(|e| e.in_model(#label))?;
                    gap -= 1;
                }
            }
            let #id = #read.map_err(|e| e.in_field(#label, #name))?;
        }
    });
    let unwrap = fields.iter().map(|f| {
        let id = f.id;
        let name = id.to_string();
        quote! {
            let #id = #id.ok_or_else(|| #k::WireError::new(
                #k::WireErrorKind::Custom("projection field not reached"), r.position(),
            ).in_field(#label, #name))?;
        }
    });
    let names: Vec<_> = fields.iter().map(|f| f.id).collect();

    // ---- encode_as_full ----
    let encode_full = if model.encode_as_full {
        let enc_arms = fields.iter().map(|f| {
            let id = f.id;
            let name = id.to_string();
            let write = if f.raw {
                quote!({ w.write_raw_value(&self.#id); Ok(()) })
            } else {
                quote!(<#src::#id as #k::SourceField>::encode(&self.#id, w))
            };
            quote! {
                if pos == <#src::#id as #k::SourceField>::POS {
                    #write.map_err(|e: #k::WireError| e.in_field(#label, #name))?;
                } else
            }
        });
        quote! {
            const _: () = assert!(#n == #src::TOTAL, "encode_as_full requires a view of every source field");

            impl #k::WireEncode for #ident {
                fn encode_wire(&self, w: &mut #k::Writer) -> #k::WireResult<()> {
                    w.write_array_len(#src::TOTAL as u32);
                    // Порядок записи — порядок источника, а не порядок объявления проекции.
                    let mut pos = 0usize;
                    while pos < #src::TOTAL {
                        #(#enc_arms)*
                        {
                            return Err(#k::WireError::new(
                                #k::WireErrorKind::Custom("projection field missing"), w.len(),
                            ).in_model(#label));
                        }
                        pos += 1;
                    }
                    Ok(())
                }
            }

            impl #ident {
                #[inline]
                pub fn encode_to_bytes(&self) -> #k::WireResult<#k::bytes::Bytes> {
                    #k::encode(self)
                }
            }
        }
    } else {
        TokenStream2::new()
    };

    let tests = projection_tests(model, ident, &fields, &k, &label)?;

    Ok(quote! {
        #(#type_checks)*
        #distinct
        #encode_full

        impl #k::WireDecode for #ident {
            const COMPLETE: bool = #n == #src::TOTAL;

            #[inline(always)]
            fn decode_wire(r: &mut #k::Reader<'_>) -> #k::WireResult<Self> {
                const LAST: usize = #last_expr;
                const IN_ORDER: bool = {
                    let p: [usize; #n] = [ #(#pos),* ];
                    let mut ok = true;
                    let mut i = 1;
                    while i < #n { if p[i - 1] >= p[i] { ok = false; } i += 1; }
                    ok
                };
                let start = r.position();
                r.descend().map_err(|e| e.in_model(#label))?;
                let n = r.read_array_len().map_err(|e| e.in_model(#label))? as usize;
                // Полный вид требует точной арности источника; частичный — лишь путь до последнего выбранного поля.
                let bad_arity = if <Self as #k::WireDecode>::COMPLETE { n != #src::TOTAL } else { n <= LAST };
                if bad_arity {
                    return Err(#k::WireError::new(
                        #k::WireErrorKind::LengthMismatch { expected: #src::TOTAL, found: n },
                        start,
                    ).in_model(#label));
                }
                if IN_ORDER {
                    // Объявление совпадает с порядком источника: прямолинейный код без цикла.
                    #(#straight)*
                    r.ascend();
                    return Ok(Self { #(#names),* });
                }
                #(#vars)*
                let mut pos = 0usize;
                while pos <= LAST {
                    #(#arms)*
                    { r.skip_value().map_err(|e| e.in_model(#label))?; }
                    pos += 1;
                }
                r.ascend();
                #(#unwrap)*
                Ok(Self { #(#names),* })
            }
        }

        impl #ident {
            /// Декодирует проекцию; хвост частичной проекции не проверяется.
            #[inline]
            pub fn decode(bytes: #k::bytes::Bytes) -> #k::WireResult<Self> {
                #k::decode(bytes)
            }

            /// Без клонирования владельца.
            #[inline]
            pub fn decode_ref(bytes: &#k::bytes::Bytes) -> #k::WireResult<Self> {
                #k::decode_ref(bytes)
            }

            /// Проекция и смещение сразу за последним прочитанным значением.
            #[inline]
            pub fn decode_prefix(bytes: &#k::bytes::Bytes) -> #k::WireResult<(Self, usize)> {
                #k::decode_prefix(bytes)
            }
        }

        #tests
    })
}

/// `test(source = Ty, cases = path)`: кодирует полные значения источника, декодирует
/// проекцию и сравнивает выбранные поля с исходными. Для `raw` независимая проверка
/// нужна отдельно (повтор адаптера не сертифицирует его): здесь проверяется лишь,
/// что срез лежит внутри исходного кадра.
fn projection_tests(
    model: &ModelAttrs,
    ident: &syn::Ident,
    fields: &[DestField],
    k: &TokenStream2,
    label: &str,
) -> Result<TokenStream2> {
    let mut out = Vec::new();
    for (i, t) in model.tests.iter().enumerate() {
        let (Some(source), Some(cases)) = (&t.source, &t.cases) else {
            return Err(Error::new(ident.span(), "projection tests use `test(source = Type, cases = path)`"));
        };
        let mod_name = format_ident!("__messagepack_tests_{}_{}", to_snake(&ident.to_string()), i);
        let compare = fields.iter().filter(|f| !f.raw).map(|f| {
            let id = f.id;
            let msg = format!("projection field `{id}` differs from the source");
            quote!(assert_eq!(p.#id, src.#id, #msg);)
        });
        let raw_checks = fields.iter().filter(|f| f.raw).map(|f| {
            let id = f.id;
            quote! {
                let frame_range = bytes.as_ptr() as usize..bytes.as_ptr() as usize + bytes.len();
                assert!(
                    p.#id.is_empty() || frame_range.contains(&(p.#id.as_ptr() as usize)),
                    "raw slice must share the source frame"
                );
            }
        });
        out.push(quote! {
            #[cfg(test)]
            #[allow(non_snake_case, unused_imports)]
            mod #mod_name {
                use super::*;

                fn __mp_sources() -> ::std::vec::Vec<#source> {
                    let v: ::std::vec::Vec<#source> = ::core::iter::IntoIterator::into_iter(#cases()).collect();
                    assert!(!v.is_empty(), "test cases hook returned no values");
                    v
                }

                #[test]
                fn projection_equals_selected_source_fields() {
                    for src in __mp_sources() {
                        let bytes = <#source>::encode_to_bytes(&src).expect("encode source");
                        let p = #ident::decode(bytes.clone()).expect("decode projection");
                        #(#compare)*
                        #(#raw_checks)*
                    }
                }

                #[test]
                fn prefix_truncations_are_rejected() {
                    for src in __mp_sources() {
                        let bytes = <#source>::encode_to_bytes(&src).expect("encode source");
                        let (_, off) = #ident::decode_prefix(&bytes).expect("decode projection");
                        for cut in 0..off {
                            assert!(
                                #ident::decode(bytes.slice(..cut)).is_err(),
                                "cut {} inside the selected prefix must be rejected ({})", cut, #label
                            );
                        }
                    }
                }
            }
        });
    }
    let _ = k;
    Ok(quote!(#(#out)*))
}

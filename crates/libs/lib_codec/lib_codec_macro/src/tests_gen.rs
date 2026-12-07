//! Генерируемые тесты: дешёвые инварианты (всегда) и отчёт покрытия.

use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::Path;

pub struct Target<'a> {
    /// Конкретный тип (для generic-моделей — из `test(ty = ..)`).
    pub ty: TokenStream2,
    /// Суффикс имени модуля.
    pub id: String,
    pub label: String,
    pub cases: Option<&'a Path>,
    /// Арность массива структуры (None у enum).
    pub arity: Option<usize>,
    pub golden: Option<&'a Path>,
}

pub fn module(krate: &TokenStream2, t: &Target) -> TokenStream2 {
    let ty = &t.ty;
    let mod_name = format_ident!("__messagepack_tests_{}", t.id);
    let label = &t.label;
    let explicit = match t.cases {
        Some(p) => quote! {
            let extra: ::std::vec::Vec<#ty> = ::core::iter::IntoIterator::into_iter(#p()).collect();
            assert!(!extra.is_empty(), "test cases hook was given but returned no values");
            out.extend(extra);
        },
        None => quote!(),
    };
    let arity = match t.arity {
        Some(total) => quote! {
            #[test]
            fn array_arity_matches_schema() {
                assert_eq!(<#ty as #krate::WireModel>::SCHEMA.fields.len(), #total);
                for original in &__mp_cases() {
                    let bytes = <#ty>::encode_to_bytes(original).expect("encode");
                    let mut r = Reader::new(&bytes);
                    assert_eq!(r.read_array_len().expect("array header") as usize, #total);
                }
            }
        },
        None => quote!(),
    };
    let golden = match t.golden {
        Some(g) => quote! {
            #[test]
            fn golden_vector() {
                let first = __mp_cases().into_iter().next().expect("golden requires at least one case");
                let bytes = <#ty>::encode_to_bytes(&first).expect("encode");
                assert_eq!(&bytes[..], #g, "wire layout changed: update golden deliberately");
            }
        },
        None => quote!(),
    };
    quote! {
        #[cfg(test)]
        #[allow(non_snake_case, unused_imports)]
        mod #mod_name {
            use super::*;
            use #krate::test_support::{
                self, CoverageReport, DefaultNo as _, DefaultYes as _, Equality, EqNo as _, EqYes as _, Probe,
                ValuesSource,
            };
            use #krate::Reader;

            fn __mp_explicit() -> ::std::vec::Vec<#ty> {
                #[allow(unused_mut)]
                let mut out = ::std::vec::Vec::new();
                #explicit
                out
            }

            fn __mp_cases() -> ::std::vec::Vec<#ty> {
                let mut out = ::std::vec::Vec::new();
                if let ::core::option::Option::Some(d) = (&Probe::<#ty>::new()).default_case() {
                    out.push(d);
                }
                out.extend(__mp_explicit());
                out
            }

            #[test]
            fn roundtrip_is_stable() {
                for original in &__mp_cases() {
                    let bytes = <#ty>::encode_to_bytes(original).expect("encode");
                    let decoded = <#ty>::decode(bytes.clone()).expect("decode");
                    let _compared = (&Probe::<#ty>::new()).compare(&decoded, original);
                    let again = <#ty>::encode_to_bytes(&decoded).expect("re-encode");
                    assert_eq!(bytes, again, "encode(decode(encode(x))) must equal encode(x)");
                }
            }

            #arity

            #[test]
            fn every_truncation_is_rejected() {
                for original in &__mp_cases() {
                    let bytes = <#ty>::encode_to_bytes(original).expect("encode");
                    for cut in 0..bytes.len() {
                        assert!(
                            <#ty>::decode(bytes.slice(..cut)).is_err(),
                            "prefix of {} bytes (of {}) must not decode", cut, bytes.len()
                        );
                    }
                }
            }

            #[test]
            fn trailing_bytes_are_rejected() {
                for original in &__mp_cases() {
                    let mut raw = <#ty>::encode_to_bytes(original).expect("encode").to_vec();
                    raw.push(0xc0);
                    assert!(<#ty>::decode(raw.into()).is_err(), "trailing byte must be rejected");
                }
            }

            #golden

            #[test]
            fn coverage_report() {
                let has_default = (&Probe::<#ty>::new()).has_default();
                let explicit = !__mp_explicit().is_empty();
                let values = match (has_default, explicit) {
                    (false, false) => ValuesSource::NoFixtures,
                    (true, false) => ValuesSource::DefaultOnly,
                    (false, true) => ValuesSource::Cases,
                    (true, true) => ValuesSource::DefaultAndCases,
                };
                let equality = if (&Probe::<#ty>::new()).has_equality() { Equality::Checked } else { Equality::NoEquality };
                test_support::record(CoverageReport {
                    model: #label,
                    target: stringify!(#ty),
                    values,
                    equality,
                    executed: !__mp_cases().is_empty(),
                });
            }
        }
    }
}

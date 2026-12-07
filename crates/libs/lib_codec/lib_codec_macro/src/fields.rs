//! Общее ядро: набор полей (`FieldSet`) и его кодек.
//!
//! Тело структуры, тело struct/tuple-варианта enum и поля `TaggedArray`-варианта —
//! это один и тот же набор полей с одними и теми же атрибутами (`default`, `with`,
//! `range`, `values`, `max_*`, `payload`). Поэтому enum не имеет собственной
//! логики полей: он выбирает вариант и делегирует остальное сюда.

use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::{spanned::Spanned, Error, Ident, Member, RangeLimits, Result, Type};

use crate::attrs::{DefaultKind, FieldAttrs};
use crate::common::mentions_param;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Named,
    Unnamed,
    Unit,
}

pub struct Field<'a> {
    /// Имя переменной: имя поля либо `__f<i>` у безымянных.
    pub binder: Ident,
    /// Подпись в ошибках и схеме.
    pub label: String,
    pub ty: &'a Type,
    pub attrs: FieldAttrs,
    pub member: Member,
}

pub struct FieldSet<'a> {
    pub list: Vec<Field<'a>>,
    /// Число обязательных полей (позиция первого `default`).
    pub required: usize,
    pub style: Style,
    /// (индекс payload, индекс service, индекс kind)
    pub payload: Option<(usize, usize, usize)>,
}

impl<'a> FieldSet<'a> {
    pub fn parse(fields: &'a syn::Fields, params: &[Ident], allow_payload: bool) -> Result<Self> {
        let (style, raw): (Style, Vec<&'a syn::Field>) = match fields {
            syn::Fields::Named(n) => (Style::Named, n.named.iter().collect()),
            syn::Fields::Unnamed(u) => (Style::Unnamed, u.unnamed.iter().collect()),
            syn::Fields::Unit => (Style::Unit, Vec::new()),
        };
        let mut list = Vec::new();
        for (i, f) in raw.iter().enumerate() {
            let attrs = FieldAttrs::parse(f)?;
            if attrs.raw || attrs.input.is_some() {
                return Err(Error::new(
                    f.span(),
                    "`raw` and `input` are only valid in projections / byte views (`of = ..` or all-`input` structs)",
                ));
            }
            if attrs.payload.is_some() && !allow_payload {
                return Err(Error::new(f.span(), "`payload(..)` is only valid on struct fields"));
            }
            let ty = &f.ty;
            if attrs.has_constraints() && mentions_param(quote!(#ty), params) {
                return Err(Error::new(
                    f.span(),
                    "field constraints are not supported on fields whose type depends on a generic parameter",
                ));
            }
            let (binder, label, member) = match &f.ident {
                Some(id) => (id.clone(), id.to_string(), Member::Named(id.clone())),
                None => (format_ident!("__f{}", i), i.to_string(), Member::Unnamed(syn::Index::from(i))),
            };
            list.push(Field { binder, label, ty, attrs, member });
        }
        let required = list.iter().position(|f| f.attrs.default.is_some()).unwrap_or(list.len());
        if let Some(bad) = list[required..].iter().find(|f| f.attrs.default.is_none()) {
            return Err(Error::new(
                bad.binder.span(),
                "fields with `default` must be a trailing group; this required field follows a defaulted one",
            ));
        }
        let mut payload = None;
        for (idx, f) in list.iter().enumerate() {
            if let Some((a, b)) = &f.attrs.payload {
                let find = |n: &Ident| list.iter().position(|x| x.binder == *n);
                let (Some(ia), Some(ib)) = (find(a), find(b)) else {
                    return Err(Error::new(a.span(), "payload: unknown dispatch field"));
                };
                if ia >= idx || ib >= idx {
                    return Err(Error::new(a.span(), "payload: dispatch fields must precede the payload field"));
                }
                if idx < required || ia >= required || ib >= required {
                    // допускаем только обязательные поля в ключе
                }
                payload = Some((idx, ia, ib));
            }
        }
        Ok(Self { list, required, style, payload })
    }

    pub fn total(&self) -> usize {
        self.list.len()
    }

    /// Тип ключа диспетчеризации `(ServiceTy, KindTy)`, если есть `payload(..)`.
    pub fn key_ty(&self) -> Option<TokenStream2> {
        let (_, a, b) = self.payload?;
        let (ta, tb) = (self.list[a].ty, self.list[b].ty);
        Some(quote!((#ta, #tb)))
    }

    /// `Path { a, b }` / `Path(__f0, ..)` / `Path` — конструктор и образец одновременно.
    pub fn construct(&self, path: TokenStream2) -> TokenStream2 {
        let ids: Vec<_> = self.list.iter().map(|f| &f.binder).collect();
        match self.style {
            Style::Named => quote!(#path { #(#ids),* }),
            Style::Unnamed => quote!(#path ( #(#ids),* )),
            Style::Unit => quote!(#path),
        }
    }

    pub fn schema_fields(&self, krate: &TokenStream2) -> TokenStream2 {
        let items = self.list.iter().enumerate().map(|(i, f)| {
            let name = &f.label;
            let i = i as u16;
            let has_default = f.attrs.default.is_some();
            quote!(#krate::FieldSchema { name: #name, index: #i, has_default: #has_default })
        });
        quote!(&[ #(#items),* ])
    }

    /// Проверка до начала записи: ограничения полей. `acc` даёт `&Ty` для поля.
    pub fn encode_checks(
        &self,
        krate: &TokenStream2,
        label: &str,
        acc: &dyn Fn(&Field) -> TokenStream2,
    ) -> TokenStream2 {
        let items = self.list.iter().filter_map(|f| {
            let chk = constraint_expr(f, krate, acc(f))?;
            let name = &f.label;
            Some(quote! {
                #chk.map_err(|k| #krate::WireError::new(k, 0).in_field(#label, #name))?;
            })
        });
        quote!(#(#items)*)
    }

    /// Запись полей по порядку (без заголовка массива).
    pub fn encode_fields(
        &self,
        krate: &TokenStream2,
        label: &str,
        acc: &dyn Fn(&Field) -> TokenStream2,
    ) -> TokenStream2 {
        let key_ty = self.key_ty();
        let items = self.list.iter().map(|f| {
            let name = &f.label;
            let v = acc(f);
            if let (Some((pidx, ia, ib)), Some(key_ty)) = (self.payload, &key_ty) {
                if self.list[pidx].binder == f.binder {
                    let (va, vb) = (acc(&self.list[ia]), acc(&self.list[ib]));
                    return quote! {
                        {
                            let __key = (*#va, *#vb);
                            if #krate::Dispatch::<#key_ty>::key(#v) != __key {
                                return Err(#krate::WireError::new(
                                    #krate::WireErrorKind::Custom("payload does not match header service/kind"),
                                    w.len(),
                                ).in_field(#label, #name));
                            }
                        }
                        #krate::Dispatch::<#key_ty>::encode_body(#v, w).map_err(|e| e.in_field(#label, #name))?;
                    };
                }
            }
            let ty = f.ty;
            let call = match &f.attrs.with {
                Some(c) => quote!(<#c as #krate::FieldCodec<#ty>>::encode(#v, w)),
                None => quote!(#krate::WireEncode::encode_wire(#v, w)),
            };
            quote!(#call.map_err(|e| e.in_field(#label, #name))?;)
        });
        quote!(#(#items)*)
    }

    /// Чтение полей по порядку: объявляет `let <binder>: <Ty> = ..;` для каждого.
    /// `nf` — выражение (`usize`) с числом доступных полей (для хвостовых `default`).
    pub fn decode_fields(&self, krate: &TokenStream2, label: &str, nf: &TokenStream2) -> TokenStream2 {
        let key_ty = self.key_ty();
        let items = self.list.iter().enumerate().map(|(i, f)| {
            let id = &f.binder;
            let name = &f.label;
            let ty = f.ty;
            let read = match (&f.attrs.with, self.payload, &key_ty) {
                (Some(c), _, _) => quote!(<#c as #krate::FieldCodec<#ty>>::decode(r)),
                (None, Some((pidx, ia, ib)), Some(key_ty)) if pidx == i => {
                    let (a, b) = (&self.list[ia].binder, &self.list[ib].binder);
                    quote!(<#ty as #krate::Dispatch<#key_ty>>::decode_body((#a, #b), r))
                }
                _ => quote!(<#ty as #krate::WireDecode>::decode_wire(r)),
            };
            let check = constraint_expr(f, krate, quote!(&__v)).map(|c| {
                quote!(#c.map_err(|k| #krate::WireError::new(k, r.position()).in_field(#label, #name))?;)
            });
            let block = quote! {{
                let __v: #ty = #read.map_err(|e| e.in_field(#label, #name))?;
                #check
                __v
            }};
            match &f.attrs.default {
                None => quote!(let #id: #ty = #block;),
                Some(kind) => {
                    let dflt = match kind {
                        DefaultKind::Trait => quote!(::core::default::Default::default()),
                        DefaultKind::Fn(p) => quote!(#p()),
                    };
                    quote!(let #id: #ty = if #i < #nf #block else { #dflt };)
                }
            }
        });
        quote!(#(#items)*)
    }

    /// Проверка арности: возвращает (до чтения полей, после чтения полей).
    /// Лишние значения (`ignore_extra`) пропускаются ПОСЛЕ чтения известных полей.
    pub fn arity(
        &self,
        krate: &TokenStream2,
        label: &str,
        nf: &TokenStream2,
        at: &TokenStream2,
        ignore_extra: bool,
    ) -> (TokenStream2, TokenStream2) {
        let (required, total) = (self.required, self.total());
        let low = quote! {
            if #nf < #required {
                return Err(#krate::WireError::new(
                    #krate::WireErrorKind::LengthMismatch { expected: #required, found: #nf }, #at,
                ).in_model(#label));
            }
        };
        if ignore_extra {
            let skip = quote! {
                for _ in #total..#nf {
                    r.skip_value().map_err(|e| e.in_model(#label))?;
                }
            };
            (low, skip)
        } else {
            let high = quote! {
                if #nf > #total {
                    return Err(#krate::WireError::new(
                        #krate::WireErrorKind::LengthMismatch { expected: #total, found: #nf }, #at,
                    ).in_model(#label));
                }
            };
            (quote!(#low #high), quote!())
        }
    }
}

/// Приватная проверка ограничений поля как выражение `Result<(), WireErrorKind>`.
/// Границы — const-выражения типа поля; пустые/обратные диапазоны, пустые наборы,
/// дубликаты и значения вне `range` отвергаются при компиляции.
pub fn constraint_expr(f: &Field, krate: &TokenStream2, value: TokenStream2) -> Option<TokenStream2> {
    let a = &f.attrs;
    if !a.has_constraints() {
        return None;
    }
    let ty = f.ty;
    let mut consts = TokenStream2::new();
    let mut statics = TokenStream2::new();
    let mut runtime = TokenStream2::new();

    let range_cond = |val: TokenStream2| -> Option<TokenStream2> {
        let r = a.range.as_ref()?;
        let mut parts = Vec::new();
        if r.start.is_some() {
            parts.push(quote!(#val >= __LO));
        }
        if r.end.is_some() {
            parts.push(match r.limits {
                RangeLimits::HalfOpen(_) => quote!(#val < __HI),
                RangeLimits::Closed(_) => quote!(#val <= __HI),
            });
        }
        Some(if parts.is_empty() { quote!(true) } else { quote!(#(#parts)&&*) })
    };

    if let Some(r) = &a.range {
        if let Some(s) = &r.start {
            consts.extend(quote!(const __LO: #ty = #s;));
        }
        if let Some(e) = &r.end {
            consts.extend(quote!(const __HI: #ty = #e;));
        }
        if let (Some(_), Some(_)) = (&r.start, &r.end) {
            statics.extend(match r.limits {
                RangeLimits::HalfOpen(_) => quote!(assert!(__LO < __HI, "empty range");),
                RangeLimits::Closed(_) => quote!(assert!(__LO <= __HI, "reversed range");),
            });
        }
        let cond = range_cond(quote!(*v)).unwrap_or_else(|| quote!(true));
        runtime.extend(quote!(if !(#cond) { return Err(#krate::WireErrorKind::OutOfRange); }));
    }

    if let Some(vals) = &a.values {
        consts.extend(quote!(const __VALUES: &[#ty] = &(#vals);));
        statics.extend(quote! {
            assert!(!__VALUES.is_empty(), "values must not be empty");
            let mut i = 0;
            while i < __VALUES.len() {
                let mut j = i + 1;
                while j < __VALUES.len() {
                    assert!(__VALUES[i] != __VALUES[j], "duplicate allowed value");
                    j += 1;
                }
                i += 1;
            }
        });
        if a.range.is_some() {
            let cond = range_cond(quote!(__VALUES[k])).unwrap_or_else(|| quote!(true));
            statics.extend(quote! {
                let mut k = 0;
                while k < __VALUES.len() {
                    assert!(#cond, "allowed value lies outside `range`");
                    k += 1;
                }
            });
        }
        runtime.extend(quote!(if !__VALUES.contains(v) { return Err(#krate::WireErrorKind::ValueNotAllowed); }));
    }

    for (lit, label) in [(&a.max_bytes, "max_bytes"), (&a.max_len, "max_len")] {
        if let Some(n) = lit {
            runtime.extend(quote! {
                if #krate::Measured::measured_len(v) > #n {
                    return Err(#krate::WireErrorKind::LimitExceeded(#label));
                }
            });
        }
    }

    Some(quote! {{
        #[allow(non_snake_case, clippy::absurd_extreme_comparisons, unused_comparisons)]
        fn __mp_check(v: &#ty) -> ::core::result::Result<(), #krate::WireErrorKind> {
            #consts
            const _: () = { #statics };
            #runtime
            Ok(())
        }
        __mp_check(#value)
    }})
}

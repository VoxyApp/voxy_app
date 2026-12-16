//! Разбор `#[messagepack(...)]` / `#[codec(...)]` на модели, варианте и поле.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{
    spanned::Spanned, DeriveInput, Error, Expr, ExprCall, ExprRange, Ident, LitInt, LitStr, Path,
    Result, Type,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CodecFormat {
    #[default]
    Mp,
    Flat,
}

impl CodecFormat {
    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "mp" => Some(CodecFormat::Mp),
            "flat" => Some(CodecFormat::Flat),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Decode,
    Encode,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Repr {
    Integer,
    TaggedArray,
    NameMap,
    /// Тело без тега: вариант выбирается внешним ключом (`dispatch_key = Ty`, `key = expr`).
    Dispatched,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Disc {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
}

impl Disc {
    pub fn ty(self) -> TokenStream2 {
        match self {
            Disc::U8 => quote!(u8),
            Disc::U16 => quote!(u16),
            Disc::U32 => quote!(u32),
            Disc::U64 => quote!(u64),
            Disc::I8 => quote!(i8),
            Disc::I16 => quote!(i16),
            Disc::I32 => quote!(i32),
            Disc::I64 => quote!(i64),
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, Disc::I8 | Disc::I16 | Disc::I32 | Disc::I64)
    }
}

pub struct Hook {
    pub call: ExprCall,
    pub on: Direction,
}

/// `test(ty = .., cases = ..)` для generic-моделей или `test(source = .., cases = ..)` для проекций.
pub struct TestSpec {
    pub ty: Option<Type>,
    pub source: Option<Type>,
    pub cases: Option<Path>,
}

pub struct ModelAttrs {
    pub name: Option<String>,
    pub version: u16,
    pub crate_path: Option<Path>,
    pub ignore_extra: bool,
    pub test_cases: Option<Path>,
    pub golden: Option<Path>,
    pub tests: Vec<TestSpec>,
    pub hooks: Vec<Hook>,
    pub of: Option<Path>,
    pub encode_as_full: bool,
    pub enum_repr: Option<Repr>,
    pub discriminant: Option<Disc>,
    pub context: Option<Type>,
    pub dispatch_key: Option<Type>,
    /// Newtype: кодируется как единственное поле (как `#[serde(transparent)]`/newtype-struct).
    pub transparent: bool,
    /// Генерировать MessagePack (`WireEncode`/`WireDecode`/`WireModel`).
    pub gen_mp: bool,
    /// Генерировать Flat (`FlatEncode`/`FlatDecode`/`FlatModel`/`FixedFlat`).
    pub gen_flat: bool,
}

/// Последний сегмент пути вида `Prefix::Name` (или просто `Name`).
fn closed_path(p: &Path, prefix: &str) -> Result<Ident> {
    let segs: Vec<_> = p.segments.iter().collect();
    match segs.as_slice() {
        [one] => Ok(one.ident.clone()),
        [first, last] if first.ident == prefix => Ok(last.ident.clone()),
        _ => Err(Error::new(p.span(), format!("expected `{prefix}::<Name>`"))),
    }
}

impl ModelAttrs {
    pub fn parse(input: &DeriveInput) -> Result<Self> {
        let mut out = ModelAttrs {
            name: None,
            version: 1,
            crate_path: None,
            ignore_extra: false,
            test_cases: None,
            golden: None,
            tests: Vec::new(),
            hooks: Vec::new(),
            of: None,
            encode_as_full: false,
            enum_repr: None,
            discriminant: None,
            context: None,
            dispatch_key: None,
            transparent: false,
            gen_mp: true,
            gen_flat: false,
        };
        let mut explicit_mp = false;
        let mut explicit_flat = false;
        for attr in input
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("messagepack") || a.path().is_ident("codec"))
        {
            let mut call: Option<ExprCall> = None;
            let mut on = Direction::Both;
            attr.parse_nested_meta(|meta| {
                let p = &meta.path;
                if p.is_ident("name") {
                    out.name = Some(meta.value()?.parse::<LitStr>()?.value());
                } else if p.is_ident("version") {
                    out.version = meta.value()?.parse::<LitInt>()?.base10_parse()?;
                } else if p.is_ident("crate_path") {
                    out.crate_path = Some(meta.value()?.parse::<LitStr>()?.parse()?);
                } else if p.is_ident("ignore_extra") {
                    out.ignore_extra = true;
                } else if p.is_ident("transparent") {
                    out.transparent = true;
                } else if p.is_ident("encode_as_full") {
                    out.encode_as_full = true;
                } else if p.is_ident("test_cases") {
                    out.test_cases = Some(meta.value()?.parse()?);
                } else if p.is_ident("golden") {
                    out.golden = Some(meta.value()?.parse()?);
                } else if p.is_ident("of") {
                    out.of = Some(meta.value()?.parse()?);
                } else if p.is_ident("context") {
                    out.context = Some(meta.value()?.parse()?);
                } else if p.is_ident("dispatch_key") {
                    out.dispatch_key = Some(meta.value()?.parse()?);
                } else if p.is_ident("test") {
                    let mut t = TestSpec {
                        ty: None,
                        source: None,
                        cases: None,
                    };
                    meta.parse_nested_meta(|m| {
                        if m.path.is_ident("ty") {
                            t.ty = Some(m.value()?.parse()?);
                        } else if m.path.is_ident("source") {
                            t.source = Some(m.value()?.parse()?);
                        } else if m.path.is_ident("cases") {
                            t.cases = Some(m.value()?.parse()?);
                        } else {
                            return Err(m.error(
                                "test(ty = .., cases = ..) or test(source = .., cases = ..)",
                            ));
                        }
                        Ok(())
                    })?;
                    out.tests.push(t);
                } else if p.is_ident("enum_repr") {
                    let path: Path = meta.value()?.parse()?;
                    out.enum_repr =
                        Some(match closed_path(&path, "EnumRepr")?.to_string().as_str() {
                            "Integer" => Repr::Integer,
                            "TaggedArray" => Repr::TaggedArray,
                            "NameMap" => Repr::NameMap,
                            "Dispatched" => Repr::Dispatched,
                            _ => {
                                return Err(Error::new(
                                    path.span(),
                                    "EnumRepr::Integer | TaggedArray | NameMap | Dispatched",
                                ))
                            }
                        });
                } else if p.is_ident("discriminant") {
                    let path: Path = meta.value()?.parse()?;
                    out.discriminant = Some(
                        match closed_path(&path, "Discriminant")?.to_string().as_str() {
                            "U8" => Disc::U8,
                            "U16" => Disc::U16,
                            "U32" => Disc::U32,
                            "U64" => Disc::U64,
                            "I8" => Disc::I8,
                            "I16" => Disc::I16,
                            "I32" => Disc::I32,
                            "I64" => Disc::I64,
                            _ => {
                                return Err(Error::new(
                                    path.span(),
                                    "Discriminant::U8..U64 | I8..I64",
                                ))
                            }
                        },
                    );
                } else if p.is_ident("flat") {
                    if explicit_flat {
                        return Err(Error::new(p.span(), "duplicate `flat` attribute"));
                    }
                    explicit_flat = true;
                } else if p.is_ident("mp") {
                    if explicit_mp {
                        return Err(Error::new(p.span(), "duplicate `mp` attribute"));
                    }
                    explicit_mp = true;
                } else if p.is_ident("codec") || p.is_ident("format") {
                    let val = meta.value()?.parse::<LitStr>()?.value();
                    match CodecFormat::parse_str(&val) {
                        Some(CodecFormat::Flat) => {
                            if explicit_flat {
                                return Err(Error::new(p.span(), "duplicate `flat` attribute"));
                            }
                            explicit_flat = true;
                        }
                        Some(CodecFormat::Mp) => {
                            if explicit_mp {
                                return Err(Error::new(p.span(), "duplicate `mp` attribute"));
                            }
                            explicit_mp = true;
                        }
                        None => return Err(Error::new(p.span(), "codec must be \"mp\" or \"flat\"")),
                    }
                } else if p.is_ident("validate") {
                    match meta.value()?.parse::<Expr>()? {
                        Expr::Call(c) => call = Some(c),
                        other => {
                            return Err(Error::new(
                                other.span(),
                                "validate expects a call like `validate = check(self, field)`",
                            ))
                        }
                    }
                } else if p.is_ident("on") {
                    let path: Path = meta.value()?.parse()?;
                    on = if path.is_ident("Decode") {
                        Direction::Decode
                    } else if path.is_ident("Encode") {
                        Direction::Encode
                    } else if path.is_ident("Both") {
                        Direction::Both
                    } else {
                        return Err(Error::new(path.span(), "on = Decode | Encode | Both"));
                    };
                } else {
                    return Err(meta.error("unknown messagepack/codec attribute"));
                }
                Ok(())
            })?;
            if let Some(call) = call {
                out.hooks.push(Hook { call, on });
            }
        }
        out.gen_flat = explicit_flat;
        out.gen_mp = explicit_mp || !explicit_flat;
        Ok(out)
    }
}
pub struct VariantAttrs {
    pub tag: Option<u64>,
    /// `key = expr` — значение ключа диспетчеризации (`EnumRepr::Dispatched`).
    pub key: Option<Expr>,
    /// `rename = ".."` — имя варианта в wire (`NameMap`), как `#[serde(rename)]`.
    pub rename: Option<String>,
}

impl VariantAttrs {
    pub fn parse(v: &syn::Variant) -> Result<Self> {
        let mut out = VariantAttrs {
            tag: None,
            key: None,
            rename: None,
        };
        for attr in v.attrs.iter().filter(|a| a.path().is_ident("messagepack") || a.path().is_ident("codec")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("tag") {
                    out.tag = Some(meta.value()?.parse::<LitInt>()?.base10_parse()?);
                    Ok(())
                } else if meta.path.is_ident("key") {
                    out.key = Some(meta.value()?.parse()?);
                    Ok(())
                } else if meta.path.is_ident("rename") {
                    out.rename = Some(meta.value()?.parse::<LitStr>()?.value());
                    Ok(())
                } else if meta.path.is_ident("flat") {
                    if out.tag.is_some() || out.key.is_some() {
                        return Err(meta.error("flat/tag/key conflict on variant"));
                    }
                    Ok(())
                } else if meta.path.is_ident("mp") {
                    Ok(())
                } else {
                    Err(meta.error("unknown messagepack/codec variant attribute (expected `tag = N` or `key = expr`)"))
                }
            })?;
        }
        Ok(out)
    }
}

pub enum DefaultKind {
    Trait,
    Fn(Path),
}

#[derive(Default)]
pub struct FieldAttrs {
    pub default: Option<DefaultKind>,
    pub with: Option<Path>,
    pub range: Option<ExprRange>,
    pub values: Option<Expr>,
    pub max_bytes: Option<LitInt>,
    pub max_len: Option<LitInt>,
    pub raw: bool,
    pub payload: Option<(Ident, Ident)>,
    /// `input = ..` / `input = a..b` — срез входа целиком (decode-only view).
    pub input: Option<ExprRange>,
    /// `#[codec(mp)]` / `#[codec(flat)]` на поле; None = наследует модель.
    pub codec: Option<CodecFormat>,
    /// `#[codec(rest)]` — trailing payload flat-кадра (только flat, последнее поле, `Bytes`/`Vec<u8>`).
    pub rest: bool,
}

impl FieldAttrs {
    pub fn has_constraints(&self) -> bool {
        self.range.is_some()
            || self.values.is_some()
            || self.max_bytes.is_some()
            || self.max_len.is_some()
    }

    pub fn parse(field: &syn::Field) -> Result<Self> {
        let mut out = FieldAttrs::default();
        for attr in field
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("messagepack") || a.path().is_ident("codec"))
        {
            attr.parse_nested_meta(|meta| {
                let p = &meta.path;
                if p.is_ident("default") {
                    out.default = Some(if meta.input.peek(syn::Token![=]) {
                        DefaultKind::Fn(meta.value()?.parse::<LitStr>()?.parse()?)
                    } else {
                        DefaultKind::Trait
                    });
                } else if p.is_ident("with") {
                    out.with = Some(meta.value()?.parse()?);
                } else if p.is_ident("raw") {
                    out.raw = true;
                } else if p.is_ident("range") {
                    match meta.value()?.parse::<Expr>()? {
                        Expr::Range(r) => out.range = Some(r),
                        other => {
                            return Err(Error::new(
                                other.span(),
                                "range expects a Rust range, e.g. 1..=100",
                            ))
                        }
                    }
                } else if p.is_ident("input") {
                    match meta.value()?.parse::<Expr>()? {
                        Expr::Range(r) => out.input = Some(r),
                        other => {
                            return Err(Error::new(
                                other.span(),
                                "input expects a range: `..` or `a..b`",
                            ))
                        }
                    }
                } else if p.is_ident("values") {
                    out.values = Some(meta.value()?.parse()?);
                } else if p.is_ident("max_bytes") {
                    out.max_bytes = Some(meta.value()?.parse()?);
                } else if p.is_ident("max_len") {
                    out.max_len = Some(meta.value()?.parse()?);
                } else if p.is_ident("payload") {
                    let (mut a, mut b) = (None, None);
                    meta.parse_nested_meta(|m| {
                        if m.path.is_ident("service") {
                            a = Some(m.value()?.parse::<Ident>()?);
                        } else if m.path.is_ident("kind") {
                            b = Some(m.value()?.parse::<Ident>()?);
                        } else {
                            return Err(m.error("payload(service = field, kind = field)"));
                        }
                        Ok(())
                    })?;
                    match (a, b) {
                        (Some(a), Some(b)) => out.payload = Some((a, b)),
                        _ => {
                            return Err(meta
                                .error("payload(service = field, kind = field) needs both keys"))
                        }
                    }
                } else if p.is_ident("rest") {
                    if out.codec.is_some() && out.codec != Some(CodecFormat::Flat) {
                        return Err(Error::new(p.span(), "`rest` is only valid on flat fields"));
                    }
                    out.codec = Some(CodecFormat::Flat);
                    out.rest = true;
                } else if p.is_ident("flat") {
                    if out.codec.is_some() {
                        return Err(Error::new(p.span(), "duplicate `codec` attribute on field"));
                    }
                    out.codec = Some(CodecFormat::Flat);
                } else if p.is_ident("mp") {
                    if out.codec.is_some() {
                        return Err(Error::new(p.span(), "duplicate `codec` attribute on field"));
                    }
                    out.codec = Some(CodecFormat::Mp);
                } else if p.is_ident("codec") || p.is_ident("format") {
                    let val = meta.value()?.parse::<LitStr>()?.value();
                    if let Some(fmt) = CodecFormat::parse_str(&val) {
                        if out.codec.is_some() {
                            return Err(Error::new(p.span(), "duplicate `codec` attribute on field"));
                        }
                        out.codec = Some(fmt);
                    } else {
                        return Err(Error::new(p.span(), "codec must be \"mp\" or \"flat\""));
                    }
                } else {
                    return Err(meta.error("unknown messagepack/codec field attribute"));
                }
                Ok(())
            })?;
        }
        Ok(out)
    }
}

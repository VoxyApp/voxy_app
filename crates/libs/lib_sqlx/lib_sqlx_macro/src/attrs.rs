//! Парсеры атрибутов `#[table]`, `#[pk]`, `#[repo]`, `#[db_type]`, `#[sqlx_type]`,
//! `#[unique]`, `#[index]`, `#[no_accessor]`, `#[domain]`.

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Attribute, DeriveInput, Ident, LitStr, Result, Token};

// =============================================================
// Struct-level attributes
// =============================================================

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Postgres,
    Sqlite,
}

impl Backend {
    pub fn database(self) -> proc_macro2::TokenStream {
        match self {
            Self::Postgres => quote::quote!(sqlx::Postgres),
            Self::Sqlite => quote::quote!(sqlx::Sqlite),
        }
    }
    pub fn placeholder(self, index: usize) -> String {
        match self {
            Self::Postgres => format!("${index}"),
            Self::Sqlite => format!("?{index}"),
        }
    }
    pub fn identifier(self, name: &str) -> String {
        match self {
            Self::Postgres => name.to_owned(),
            Self::Sqlite => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }
    pub fn table(self, name: &str) -> String {
        match self {
            Self::Postgres => name.to_owned(),
            Self::Sqlite => name
                .split('.')
                .map(|s| self.identifier(s))
                .collect::<Vec<_>>()
                .join("."),
        }
    }
}

#[derive(Default, Clone)]
pub struct RepoAttrs {
    /// `#[repo(partial)]` — не генерировать `NewXxx`/`insert`.
    ///
    /// Означает: проекция не содержит всех полей, нужных для INSERT
    /// (есть NOT NULL-колонки без DEFAULT, которых нет в структуре).
    ///
    /// `UpdateXxx`/`update` при этом генерируются — если в структуре есть
    /// SET-поля. Это осмысленный способ точечного update.
    pub partial: bool,
    pub scoped: bool,
    pub revisioned: bool,
    pub backend: Backend,

    /// `#[pk(...)]` — компоненты PK в порядке следования.
    pub pk: Vec<Ident>,

    /// `#[repo(domain(User))]` — активирует доменную проекцию.
    ///
    /// Если указано, `find_*` возвращают `User` вместо `Self`, а
    /// `find_*_raw` — сырой `DbUser`. Генерируется
    /// `impl From<DbUser> for User`.
    ///
    /// Требует хотя бы одно поле с `#[domain]`.
    pub domain: Option<syn::Path>,
}

pub fn parse_table(input: &DeriveInput) -> Result<String> {
    for attr in &input.attrs {
        if attr.path().is_ident("table") {
            let lit: LitStr = attr.parse_args()?;
            return Ok(lit.value());
        }
    }
    Err(syn::Error::new_spanned(
        input,
        "missing #[table(\"...\")] attribute on struct",
    ))
}

pub fn parse_repo_attrs(input: &DeriveInput) -> Result<RepoAttrs> {
    let mut out = RepoAttrs::default();
    let mut backend_seen = false;

    for attr in &input.attrs {
        if attr.path().is_ident("repo") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("partial") {
                    out.partial = true;
                    Ok(())
                } else if meta.path.is_ident("revisioned") {
                    out.revisioned = true;
                    Ok(())
                } else if meta.path.is_ident("scoped") {
                    out.scoped = true;
                    Ok(())
                } else if meta.path.is_ident("backend") {
                    if backend_seen {
                        return Err(meta.error("duplicate backend"));
                    }
                    backend_seen = true;
                    let value: LitStr = meta.value()?.parse()?;
                    out.backend = match value.value().as_str() {
                        "postgres" => Backend::Postgres,
                        "sqlite" => Backend::Sqlite,
                        _ => {
                            return Err(syn::Error::new_spanned(
                                value,
                                "expected backend postgres or sqlite",
                            ))
                        }
                    };
                    Ok(())
                } else if meta.path.is_ident("domain") {
                    let content;
                    syn::parenthesized!(content in meta.input);
                    let path: syn::Path = content.parse()?;
                    out.domain = Some(path);
                    Ok(())
                } else {
                    Err(meta.error(
                        "unknown #[repo(...)] flag on struct; \
                         expected `partial`, `scoped`, `revisioned`, `backend`, or `domain(SomeType)`",
                    ))
                }
            })?;
        }

        if attr.path().is_ident("pk") {
            let idents = attr.parse_args_with(Punctuated::<Ident, Token![,]>::parse_terminated)?;
            out.pk = idents.into_iter().collect();
        }
    }

    if out.pk.is_empty() {
        return Err(syn::Error::new_spanned(
            input,
            "missing #[pk(...)] attribute; e.g. #[pk(id)] or #[pk(tenant_id, id)]",
        ));
    }

    Ok(out)
}

// =============================================================
// Field-level attributes
// =============================================================

#[derive(Default, Clone, Copy)]
pub struct FieldRepoAttrs {
    /// `#[repo(returning)]` — БД генерирует значение при INSERT,
    /// возвращает через `RETURNING`.
    pub returning: bool,

    /// `#[repo(insert_skip)]` — БД заполняет через `DEFAULT` при INSERT,
    /// но поле не биндится и не возвращается.
    pub insert_skip: bool,

    /// `#[repo(update_skip)]` — поле не меняется через UPDATE.
    pub update_skip: bool,
}

pub fn parse_field_repo_attrs(attrs: &[Attribute]) -> Result<FieldRepoAttrs> {
    let mut out = FieldRepoAttrs::default();

    for attr in attrs {
        if !attr.path().is_ident("repo") {
            continue;
        }
        if matches!(attr.meta, syn::Meta::Path(_)) {
            continue;
        }

        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("returning") {
                out.returning = true;
                Ok(())
            } else if meta.path.is_ident("insert_skip") {
                out.insert_skip = true;
                Ok(())
            } else if meta.path.is_ident("update_skip") {
                out.update_skip = true;
                Ok(())
            } else if meta.path.is_ident("audit") {
                out.insert_skip = true;
                out.update_skip = true;
                Ok(())
            } else {
                Err(meta.error(
                    "unknown #[repo(...)] flag on field; expected \
                     `returning`, `insert_skip`, `update_skip`, or `audit`",
                ))
            }
        })?;
    }

    Ok(out)
}

/// Спецификация поля в доменной проекции.
///
/// Возвращается `parse_domain_field`.
#[derive(Default, Clone)]
pub struct FieldDomainAttrs {
    /// `#[domain]` — поле участвует в домене.
    pub present: bool,

    /// `#[domain(convert = "...")]` — функция, применяемая поверх `db_type`.
    ///
    /// Порядок: `db.field → db_type (FromDb/TryFromDb) → convert`.
    ///
    /// **Тип возврата `convert` определяет тип поля в домене.** Макрос его
    /// не знает — компилятор сверит с полем структуры-домена при генерации
    /// `From<Db> for Domain`.
    ///
    /// Если `convert` отсутствует — тип берётся из `db_type` (или из `rust_type`
    /// поля, если `db_type` тоже нет).
    ///
    /// Пример: `fn tenant_converter(v: TenantId) -> u32` — в домене поле
    /// станет `u32`, хотя в БД это `i64`, а доменный тип — `TenantId`.
    pub convert: Option<syn::Path>,

    /// `#[domain(rename = "...")]` — имя поля в домене.
    pub rename: Option<Ident>,
}

pub fn parse_domain_field(attrs: &[Attribute]) -> Result<FieldDomainAttrs> {
    let mut out = FieldDomainAttrs::default();

    for attr in attrs {
        if !attr.path().is_ident("domain") {
            continue;
        }

        out.present = true;

        // Голый #[domain]
        if matches!(attr.meta, syn::Meta::Path(_)) {
            continue;
        }

        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("convert") {
                let lit: LitStr = meta.value()?.parse()?;
                out.convert = Some(lit.parse()?);
                Ok(())
            } else if meta.path.is_ident("rename") {
                let lit: LitStr = meta.value()?.parse()?;
                out.rename = Some(Ident::new(&lit.value(), lit.span()));
                Ok(())
            } else {
                Err(meta.error(
                    "unknown #[domain(...)] flag on field; \
                     expected `convert` or `rename`",
                ))
            }
        })?;
    }

    Ok(out)
}

#[derive(Clone)]
pub struct DbTypeAttr {
    pub path: syn::Path,
    pub uuid: bool,
    pub safe: bool,
}

pub fn parse_db_type(attrs: &[Attribute]) -> Result<Option<DbTypeAttr>> {
    use syn::Token;

    for attr in attrs {
        if !attr.path().is_ident("db_type") {
            continue;
        }

        let items = attr.parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated)?;

        let mut iter = items.into_iter();

        let first = iter.next().ok_or_else(|| {
            syn::Error::new_spanned(attr, "#[db_type(...)] must contain a type path")
        })?;

        let path = match first {
            syn::Meta::Path(p) => p,
            other => {
                return Err(syn::Error::new_spanned(
                    &other,
                    "#[db_type(...)]: first argument must be a type path",
                ))
            }
        };

        let mut safe = false;
        let mut uuid = false;
        for item in iter {
            match item {
                syn::Meta::Path(p) if p.is_ident("safe") => safe = true,
                syn::Meta::Path(p) if p.is_ident("uuid") => uuid = true,
                other => {
                    return Err(syn::Error::new_spanned(
                        &other,
                        "unknown #[db_type(...)] flag; expected `safe`",
                    ))
                }
            }
        }

        return Ok(Some(DbTypeAttr { path, safe, uuid }));
    }
    Ok(None)
}

pub fn parse_no_accessor(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("no_accessor"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IndexKind {
    Unique,
    Index,
}

pub fn parse_index_kind(attrs: &[Attribute]) -> Result<Option<IndexKind>> {
    let mut unique_span: Option<proc_macro2::Span> = None;
    let mut index_span: Option<proc_macro2::Span> = None;

    for attr in attrs {
        if attr.path().is_ident("unique") {
            unique_span = Some(attr.span());
        } else if attr.path().is_ident("index") {
            index_span = Some(attr.span());
        }
    }

    match (unique_span, index_span) {
        (Some(_), Some(span)) => Err(syn::Error::new(
            span,
            "`#[unique]` and `#[index]` cannot be used on the same field; remove one",
        )),
        (Some(_), None) => Ok(Some(IndexKind::Unique)),
        (None, Some(_)) => Ok(Some(IndexKind::Index)),
        (None, None) => Ok(None),
    }
}

pub fn parse_sqlx_type(attrs: &[Attribute]) -> Result<Option<String>> {
    for attr in attrs {
        if attr.path().is_ident("sqlx_type") {
            let lit: LitStr = attr.parse_args()?;
            return Ok(Some(lit.value()));
        }
    }
    Ok(None)
}

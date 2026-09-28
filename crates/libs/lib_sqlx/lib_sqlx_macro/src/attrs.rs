//! Парсеры атрибутов `#[table]`, `#[pk]`, `#[repo]`, `#[db_type]`, `#[sqlx_type]`,
//! `#[unique]`, `#[index]`, `#[no_accessor]`.

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Attribute, DeriveInput, Ident, LitStr, Result, Token};

// =============================================================
// Struct-level attributes
// =============================================================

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

    /// `#[pk(...)]` — компоненты PK в порядке следования.
    pub pk: Vec<Ident>,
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

    for attr in &input.attrs {
        if attr.path().is_ident("repo") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("partial") {
                    out.partial = true;
                    Ok(())
                } else {
                    Err(meta.error("unknown #[repo(...)] flag on struct; expected `partial`"))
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
    /// возвращает через `RETURNING`. Поле не биндится в INSERT
    /// и не участвует в UPDATE.
    pub returning: bool,

    /// `#[repo(insert_skip)]` — БД заполняет через `DEFAULT` при INSERT,
    /// но поле не биндится и не возвращается. При UPDATE поле **может**
    /// меняться (если не помечено ещё и `update_skip`).
    pub insert_skip: bool,

    /// `#[repo(update_skip)]` — поле не меняется через UPDATE.
    /// При INSERT поле **может** биндиться (если не помечено `insert_skip`).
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
                // Шорткат: insert_skip + update_skip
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

#[derive(Clone)]
pub struct DbTypeAttr {
    pub path: syn::Path,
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
        for item in iter {
            match item {
                syn::Meta::Path(p) if p.is_ident("safe") => safe = true,
                other => {
                    return Err(syn::Error::new_spanned(
                        &other,
                        "unknown #[db_type(...)] flag; expected `safe`",
                    ))
                }
            }
        }

        return Ok(Some(DbTypeAttr { path, safe }));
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

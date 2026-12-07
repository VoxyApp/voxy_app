use std::fmt;

/// Вид ошибки кодека. Все варианты `Copy`: без аллокаций на пути ошибки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireErrorKind {
    UnexpectedEof,
    TypeMismatch { expected: &'static str, found: u8 },
    IntOutOfRange,
    LengthMismatch { expected: usize, found: usize },
    LimitExceeded(&'static str),
    InvalidUtf8,
    TrailingBytes,
    UnknownDiscriminant(u64),
    UnknownVariant,
    OutOfRange,
    ValueNotAllowed,
    Validation(&'static str),
    Custom(&'static str),
}

/// Данные ошибки: вид + смещение + модель/поле (если известны).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireErrorData {
    pub kind: WireErrorKind,
    pub offset: usize,
    pub model: &'static str,
    pub field: &'static str,
}

/// Ошибка кодека. Это один указатель: `Result<T, WireError>` остаётся
/// компактным и возвращается в регистрах на успешном пути; память выделяется
/// только когда ошибка действительно случилась (без форматирования строк).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(Box<WireErrorData>);

impl core::ops::Deref for WireError {
    type Target = WireErrorData;
    fn deref(&self) -> &WireErrorData {
        &self.0
    }
}

pub type WireResult<T> = Result<T, WireError>;

impl WireError {
    #[cold]
    #[inline(never)]
    pub fn new(kind: WireErrorKind, offset: usize) -> Self {
        Self(Box::new(WireErrorData { kind, offset, model: "", field: "" }))
    }

    /// Привязывает ошибку к модели (если ещё не привязана).
    #[cold]
    pub fn in_model(mut self, model: &'static str) -> Self {
        if self.0.model.is_empty() {
            self.0.model = model;
        }
        self
    }

    /// Привязывает ошибку к полю (самое внутреннее поле побеждает).
    #[cold]
    pub fn in_field(mut self, model: &'static str, field: &'static str) -> Self {
        if self.0.model.is_empty() {
            self.0.model = model;
            self.0.field = field;
        }
        self
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0.kind)?;
        if !self.0.model.is_empty() {
            write!(f, " in {}", self.0.model)?;
            if !self.0.field.is_empty() {
                write!(f, ".{}", self.0.field)?;
            }
        }
        write!(f, " at byte {}", self.0.offset)
    }
}

impl std::error::Error for WireError {}

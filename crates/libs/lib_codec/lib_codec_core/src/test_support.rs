//! Опорные типы для сгенерированных тестов: обнаружение `Default` и `PartialEq + Debug`
//! без текстового анализа derive (autoref-специализация на конкретном типе).

use core::fmt::Debug;
use core::marker::PhantomData;

pub struct Probe<T>(PhantomData<T>);

impl<T> Probe<T> {
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T> Default for Probe<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub trait DefaultYes<T> {
    fn default_case(&self) -> Option<T>;
    fn has_default(&self) -> bool;
}
impl<T: Default> DefaultYes<T> for Probe<T> {
    fn default_case(&self) -> Option<T> {
        Some(T::default())
    }
    fn has_default(&self) -> bool {
        true
    }
}
pub trait DefaultNo<T> {
    fn default_case(&self) -> Option<T>;
    fn has_default(&self) -> bool;
}
impl<T> DefaultNo<T> for &Probe<T> {
    fn default_case(&self) -> Option<T> {
        None
    }
    fn has_default(&self) -> bool {
        false
    }
}

/// `true`, если сравнение выполнено (тип `PartialEq + Debug`); иначе `no-equality`.
pub trait EqYes<T> {
    fn compare(&self, a: &T, b: &T) -> bool;
    fn has_equality(&self) -> bool;
}
impl<T: PartialEq + Debug> EqYes<T> for Probe<T> {
    fn compare(&self, a: &T, b: &T) -> bool {
        assert_eq!(a, b, "value roundtrip");
        true
    }
    fn has_equality(&self) -> bool {
        true
    }
}
pub trait EqNo<T> {
    fn compare(&self, a: &T, b: &T) -> bool;
    fn has_equality(&self) -> bool;
}
impl<T> EqNo<T> for &Probe<T> {
    fn compare(&self, _: &T, _: &T) -> bool {
        false
    }
    fn has_equality(&self) -> bool {
        false
    }
}

/// Откуда взяты значения для roundtrip. `DefaultOnly` — «структура проверена на
/// одном `Default`, значения и границы не покрыты», а не полное покрытие.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValuesSource {
    NoFixtures,
    DefaultOnly,
    Cases,
    DefaultAndCases,
}

/// Проверено ли равенство значений (`PartialEq + Debug`) или фиксируется `no-equality`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Equality {
    Checked,
    NoEquality,
}

/// Независимые измерения покрытия одной модели. Compilation без тестов — не прохождение.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageReport {
    pub model: &'static str,
    pub target: &'static str,
    pub values: ValuesSource,
    pub equality: Equality,
    /// Roundtrip реально выполнен хотя бы на одном значении.
    pub executed: bool,
}

static REPORTS: std::sync::Mutex<Vec<CoverageReport>> = std::sync::Mutex::new(Vec::new());

/// Регистрирует отчёт (вызывается сгенерированным тестом `coverage_report`).
pub fn record(report: CoverageReport) {
    if let Ok(mut g) = REPORTS.lock() {
        g.push(report);
    }
    eprintln!(
        "lib_codec-coverage model={} target={} values={:?} equality={:?} executed={}",
        report.model, report.target, report.values, report.equality, report.executed
    );
}

/// Все отчёты, записанные в этом процессе.
pub fn reports() -> Vec<CoverageReport> {
    REPORTS.lock().map(|g| g.clone()).unwrap_or_default()
}

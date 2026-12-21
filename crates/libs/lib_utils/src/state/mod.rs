mod guard;
#[cfg(test)]
mod tests;

use crate::runtime::{MaybeSend, MaybeSync};
use std::{clone, sync::Arc};
use tokio::sync::watch;

pub use guard::ShadowGuard;

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

pub struct StateHandle<T: Clone + MaybeSend + MaybeSync + 'static> {
    tx: watch::Sender<Arc<T>>,
    rx: watch::Receiver<Arc<T>>,
}

impl<T: Clone + MaybeSend + MaybeSync + 'static> StateHandle<T> {
    pub fn new(initial: T) -> Self {
        let (tx, rx) = watch::channel(Arc::new(initial));
        Self { tx, rx }
    }

    pub fn split(self) -> (StateWriter<T>, StateReader<T>) {
        (StateWriter::new(self.tx), StateReader::new(self.rx))
    }
}

pub struct StateWriter<T: Clone + MaybeSend + MaybeSync + 'static> {
    tx: watch::Sender<Arc<T>>,
    shadow: Arc<T>,
}

impl<T: Clone + MaybeSend + MaybeSync + 'static> StateWriter<T> {
    fn new(tx: watch::Sender<Arc<T>>) -> Self {
        let shadow = tx.borrow().clone();
        Self { tx, shadow }
    }

    /// Начать модификацию — получить мутабельный доступ к shadow копии
    #[inline(always)]
    pub fn begin_modify(&mut self) -> &mut T {
        Arc::make_mut(&mut self.shadow)
    }

    /// Применить изменения — атомарно подменить Arc и уведомить читателей
    #[inline(always)]
    pub fn commit(&mut self) {
        self.tx.send_replace(self.shadow.clone());
    }

    /// Отменить изменения — вернуться к последней закоммиченной версии
    #[inline(always)]
    pub fn rollback(&mut self) {
        self.shadow = self.tx.borrow().clone();
    }

    /// Модифицировать и сразу закоммитить.
    ///
    /// Если `f` паникует, `shadow` откатывается к последней закоммиченной
    /// версии через `ShadowGuard::drop`.
    pub fn modify<F>(&mut self, f: F)
    where
        F: FnOnce(&mut T),
    {
        let mut guard = ShadowGuard::new(self);
        f(guard.begin_modify());
        guard.commit();
    }

    /// Модифицировать с предикатом — коммитить только если `f` вернул true.
    ///
    /// Если `f` паникует или вернул false, `shadow` откатывается через
    /// `ShadowGuard::drop`.
    pub fn modify_if<F>(&mut self, mut f: F) -> bool
    where
        F: FnMut(&mut T) -> bool,
    {
        let mut guard = ShadowGuard::new(self);
        let modified = f(guard.begin_modify());
        if modified {
            guard.commit();
        }
        modified
    }

    /// Атомарная замена всего значения
    pub fn set(&mut self, value: T) {
        self.shadow = Arc::new(value);
        self.commit();
    }

    /// Получить текущее значение
    #[inline(always)]
    pub fn get_arc(&self) -> Arc<T> {
        self.get().clone()
    }

    /// Получить текущее значение
    #[inline(always)]
    pub fn get<'a>(&'a self) -> tokio::sync::watch::Ref<'a, Arc<T>> {
        self.tx.borrow()
    }

    /// Создать новый reader
    #[inline(always)]
    pub fn subscribe(&self) -> StateReader<T> {
        StateReader::new(self.tx.subscribe())
    }
}

#[derive(Debug)]
pub struct StateReader<T: Clone + MaybeSend + MaybeSync + 'static> {
    rx: watch::Receiver<Arc<T>>,
}

impl<T: Clone + MaybeSend + MaybeSync + 'static> StateReader<T> {
    fn new(rx: watch::Receiver<Arc<T>>) -> Self {
        Self { rx }
    }

    /// Получить текущее значение
    pub fn get<'a>(&'a self) -> tokio::sync::watch::Ref<'a, Arc<T>> {
        self.rx.borrow()
    }

    /// Получить текущее значение
    pub fn get_arc(&self) -> Arc<T> {
        self.rx.borrow().clone()
    }

    /// Получить текущее значение и пометить его как просмотренное,
    /// чтобы следующий `next_change()` ждал именно НОВОГО изменения.
    #[inline(always)]
    pub fn get_arc_and_update(&mut self) -> Arc<T> {
        self.rx.borrow_and_update().clone()
    }

    /// Подождать изменений
    pub async fn wait_for<F>(&mut self, mut predicate: F) -> Arc<T>
    where
        F: FnMut(&T) -> bool,
    {
        loop {
            let current = self.get_arc_and_update();
            if predicate(&current) {
                return current;
            }

            if self.rx.changed().await.is_err() {
                return self.get_arc_and_update();
            }
        }
    }

    /// Подождать следующего изменения
    pub async fn next_change(&mut self) -> Option<Arc<T>> {
        self.rx.changed().await.ok()?;
        Some(self.get_arc_and_update())
    }

    /// Создать новый reader
    pub fn subscribe(&self) -> StateReader<T> {
        StateReader::new(self.rx.clone())
    }
}

impl<T: Clone + MaybeSend + MaybeSync + 'static> clone::Clone for StateReader<T> {
    fn clone(&self) -> Self {
        self.subscribe()
    }
}

use super::StateWriter;

/// Guard, который откатывает `shadow` к последней закоммиченной версии,
/// если `commit` не был вызван.
///
/// Нужен для panic safety: если `f` в `modify` или `modify_if` паникует,
/// `shadow` не останется в полу-модифицированном состоянии.
///
/// Использование:
/// ```ignore
/// let mut guard = ShadowGuard::new(self);
/// f(guard.begin_modify());
/// guard.commit();   // выставляет committed = true, drop не откатит
/// // если f паникнул или commit не вызван — drop вызовет rollback
/// ```
pub(super) struct ShadowGuard<'a, T: Clone + Send + Sync + 'static> {
    writer: &'a mut StateWriter<T>,
    committed: bool,
}

impl<'a, T: Clone + Send + Sync + 'static> ShadowGuard<'a, T> {
    pub(super) fn new(writer: &'a mut StateWriter<T>) -> Self {
        Self {
            writer,
            committed: false,
        }
    }

    /// Получить мутабельный доступ к `shadow` через `begin_modify`.
    #[inline(always)]
    pub(super) fn begin_modify(&mut self) -> &mut T {
        self.writer.begin_modify()
    }

    /// Закоммитить изменения и пометить guard как «завершённый».
    #[inline(always)]
    pub(super) fn commit(&mut self) {
        self.writer.commit();
        self.committed = true;
    }
}

impl<T: Clone + Send + Sync + 'static> Drop for ShadowGuard<'_, T> {
    fn drop(&mut self) {
        if !self.committed {
            self.writer.rollback();
        }
    }
}

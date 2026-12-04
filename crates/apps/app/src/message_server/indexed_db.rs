//! IndexedDB v2 mechanics. Payloads stay opaque strings; only safe integer metadata
//! passes through JSON/JS numbers. All chained requests are queued in IDB callbacks.
use super::{MAX_PAGE_BYTES, MAX_PAYLOAD_BYTES, Row};
use js_sys::{Array, JSON, Promise};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{
    IdbCursorDirection, IdbCursorWithValue, IdbDatabase, IdbKeyRange, IdbObjectStore,
    IdbObjectStoreParameters, IdbRequest, IdbTransaction, IdbTransactionMode,
};

#[cfg(test)]
#[path = "indexed_db_browser_tests.rs"]
mod browser_tests;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
fn err(e: JsValue) -> String {
    super::js_error(e)
}
fn encode<T: Serialize>(v: &T) -> Result<JsValue, String> {
    JSON::parse(&serde_json::to_string(v).map_err(|e| e.to_string())?).map_err(err)
}
fn decode<T: DeserializeOwned>(v: &JsValue) -> Result<T, String> {
    let text = JSON::stringify(v)
        .map_err(err)?
        .as_string()
        .ok_or("invalid IndexedDB record")?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}
fn bounded(payload: &str) -> Result<(), String> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err("IndexedDB payload exceeds byte limit".into());
    }
    Ok(())
}
fn validate(row: &Row) -> Result<(), String> {
    bounded(&row.payload)?;
    if !(1..MAX_SAFE).contains(&row.sequence)
        || !(1..=MAX_SAFE).contains(&row.revision)
        || row.version != 1
        || row.tombstone != 0
    {
        return Err("invalid IndexedDB row metadata".into());
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct StoredRow {
    scope: String,
    #[serde(flatten)]
    row: Row,
}
#[derive(Serialize, Deserialize)]
pub(super) struct PendingRow {
    pub account: String,
    pub scope: String,
    pub nonce: String,
    pub payload: String,
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct NonceRow {
    scope: String,
    nonce: String,
    body: String,
    payload: String,
}

// Own every event handler until commit/abort (or cancellation). In particular,
// request success never acknowledges a write. Drop breaks callback/state cycles.
struct State<T> {
    value: Option<T>,
    failure: Option<String>,
    handlers: Vec<(IdbRequest, Closure<dyn FnMut()>)>,
}
type Shared<T> = Rc<RefCell<State<T>>>;
type Next<T> = (
    IdbRequest,
    Box<dyn FnMut(JsValue, &mut T) -> Result<(), String>>,
);
struct Transaction<T> {
    tx: IdbTransaction,
    state: Shared<T>,
    promise: Promise,
    _complete: Closure<dyn FnMut()>,
    _abort: Closure<dyn FnMut()>,
    finished: bool,
}
impl<T: 'static> Transaction<T> {
    fn new(db: &IdbDatabase, stores: &[&str], write: bool, value: T) -> Result<Self, String> {
        let names = Array::new();
        for name in stores {
            names.push(&JsValue::from_str(name));
        }
        let mode = if write {
            IdbTransactionMode::Readwrite
        } else {
            IdbTransactionMode::Readonly
        };
        let tx = db
            .transaction_with_str_sequence_and_mode(&names, mode)
            .map_err(err)?;
        let state = Rc::new(RefCell::new(State {
            value: Some(value),
            failure: None,
            handlers: Vec::new(),
        }));
        let mut complete = None;
        let mut abort = None;
        let promise = Promise::new(&mut |resolve, reject| {
            complete = Some(Closure::wrap(Box::new(move || {
                let _ = resolve.call0(&JsValue::UNDEFINED);
            }) as Box<dyn FnMut()>));
            let tx = tx.clone();
            abort = Some(Closure::wrap(Box::new(move || {
                let message = tx
                    .error()
                    .map(|e| e.message())
                    .unwrap_or_else(|| "IndexedDB transaction aborted".into());
                let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&message));
            }) as Box<dyn FnMut()>));
        });
        let complete = complete.ok_or("missing transaction completion handler")?;
        let abort = abort.ok_or("missing transaction abort handler")?;
        tx.set_oncomplete(Some(complete.as_ref().unchecked_ref()));
        tx.set_onabort(Some(abort.as_ref().unchecked_ref()));
        Ok(Self {
            tx,
            state,
            promise,
            _complete: complete,
            _abort: abort,
            finished: false,
        })
    }
    fn store(&self, name: &str) -> Result<IdbObjectStore, String> {
        self.tx.object_store(name).map_err(err)
    }
    fn on(
        &self,
        request: IdbRequest,
        mut action: impl FnMut(JsValue, &mut T) -> Result<(), String> + 'static,
    ) {
        let state = Rc::clone(&self.state);
        on_success(&self.state, &self.tx, request, move |v| {
            let mut state = state.borrow_mut();
            action(v, state.value.as_mut().ok_or("missing transaction result")?)
        });
    }
    fn chain(
        &self,
        request: IdbRequest,
        mut action: impl FnMut(JsValue, &mut T) -> Result<Option<Next<T>>, String> + 'static,
    ) {
        let state = Rc::clone(&self.state);
        let transaction = self.tx.clone();
        on_success(&self.state, &self.tx, request, move |v| {
            let next = {
                let mut data = state.borrow_mut();
                action(v, data.value.as_mut().ok_or("missing transaction result")?)?
            };
            if let Some((request, mut action)) = next {
                let output = Rc::clone(&state);
                on_success(&state, &transaction, request, move |v| {
                    let mut data = output.borrow_mut();
                    action(v, data.value.as_mut().ok_or("missing transaction result")?)
                });
            }
            Ok(())
        });
    }
    async fn finish(mut self) -> Result<T, String> {
        let result = self.promise.clone().await.map_err(err);
        self.finished = true;
        let mut state = self.state.borrow_mut();
        if let Some(failure) = state.failure.take() {
            return Err(failure);
        }
        result?;
        state
            .value
            .take()
            .ok_or_else(|| "missing transaction result".into())
    }
}
impl<T> Drop for Transaction<T> {
    fn drop(&mut self) {
        self.tx.set_oncomplete(None);
        self.tx.set_onabort(None);
        for (request, _) in self.state.borrow_mut().handlers.drain(..) {
            request.set_onsuccess(None);
        }
        if !self.finished {
            let _ = self.tx.abort();
        }
    }
}
fn on_success<T: 'static>(
    state: &Shared<T>,
    tx: &IdbTransaction,
    request: IdbRequest,
    mut action: impl FnMut(JsValue) -> Result<(), String> + 'static,
) {
    let shared = Rc::clone(state);
    let tx = tx.clone();
    let req = request.clone();
    let callback = Closure::wrap(Box::new(move || {
        let result = req.result().map_err(err).and_then(&mut action);
        if let Err(failure) = result {
            shared.borrow_mut().failure = Some(failure);
            let _ = tx.abort();
        }
    }) as Box<dyn FnMut()>);
    request.set_onsuccess(Some(callback.as_ref().unchecked_ref()));
    state.borrow_mut().handlers.push((request, callback));
}
fn key_range(scope: &str, start: i64, end: i64, upper_open: bool) -> Result<IdbKeyRange, String> {
    IdbKeyRange::bound_with_lower_open_and_upper_open(
        &encode(&(scope, start))?,
        &encode(&(scope, end))?,
        false,
        upper_open,
    )
    .map_err(err)
}
fn latest_request(store: &IdbObjectStore, scope: &str) -> Result<IdbRequest, String> {
    store
        .open_cursor_with_range_and_direction(
            &JsValue::from(key_range(scope, 1, MAX_SAFE, false)?),
            IdbCursorDirection::Prev,
        )
        .map_err(err)
}
fn cursor(value: JsValue) -> Result<Option<IdbCursorWithValue>, String> {
    if value.is_null() || value.is_undefined() {
        Ok(None)
    } else {
        value.dyn_into().map(Some).map_err(err)
    }
}

pub(super) struct Database {
    db: IdbDatabase,
    _version_change: Closure<dyn FnMut()>,
}
impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexedDB")
            .field("name", &self.db.name())
            .finish()
    }
}
impl Database {
    pub(super) fn close(&self) {
        self.db.close();
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        self.db.set_onversionchange(None);
        self.db.close();
    }
}
// Open/delete handlers are also scoped across await, including blocked requests.
struct OpenHandlers {
    request: web_sys::IdbOpenDbRequest,
    _success: Closure<dyn FnMut()>,
    _error: Closure<dyn FnMut()>,
    _blocked: Closure<dyn FnMut()>,
    _upgrade: Closure<dyn FnMut()>,
    settled: Rc<RefCell<bool>>,
}
impl Drop for OpenHandlers {
    fn drop(&mut self) {
        *self.settled.borrow_mut() = true;
        if self.request.ready_state() == web_sys::IdbRequestReadyState::Pending {
            // IDB open/delete cannot be canceled. Transfer handlers to JS until
            // the terminal event clears them; unused handlers are GC-owned.
            for callback in [
                &mut self._success,
                &mut self._error,
                &mut self._blocked,
                &mut self._upgrade,
            ] {
                let owned =
                    std::mem::replace(callback, Closure::wrap(Box::new(|| {}) as Box<dyn FnMut()>));
                let _ = owned.into_js_value();
            }
        } else {
            clear_open_handlers(&self.request);
        }
    }
}
fn clear_open_handlers(request: &web_sys::IdbOpenDbRequest) {
    request.set_onsuccess(None);
    request.set_onerror(None);
    request.set_onblocked(None);
    request.set_onupgradeneeded(None);
}
async fn open_request(request: web_sys::IdbOpenDbRequest, name: &str) -> Result<JsValue, String> {
    let mut callbacks = None;
    let settled = Rc::new(RefCell::new(false));
    let failure = Rc::new(RefCell::new(None::<String>));
    let promise = Promise::new(&mut |resolve, reject| {
        let req = request.clone();
        let canceled = Rc::clone(&settled);
        let reject_success = reject.clone();
        let ok = Closure::wrap(Box::new(move || {
            clear_open_handlers(&req);
            match req.result() {
                Ok(value) => {
                    if *canceled.borrow() {
                        if let Some(db) = value.dyn_ref::<IdbDatabase>() {
                            db.close();
                        }
                    } else {
                        let _ = resolve.call1(&JsValue::UNDEFINED, &value);
                    }
                }
                Err(e) => {
                    let _ = reject_success.call1(&JsValue::UNDEFINED, &e);
                }
            }
        }) as Box<dyn FnMut()>);
        let reject_error = reject.clone();
        let req = request.clone();
        let fail = Closure::wrap(Box::new(move || {
            clear_open_handlers(&req);
            let message = req
                .error()
                .ok()
                .flatten()
                .map(|e| e.message())
                .unwrap_or_else(|| "IndexedDB open/reset failed".into());
            let _ = reject_error.call1(&JsValue::UNDEFINED, &JsValue::from_str(&message));
        }) as Box<dyn FnMut()>);
        let message = format!("IndexedDB open/reset blocked: {name}; close other tabs");
        let blocked = Closure::wrap(Box::new(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&message));
        }) as Box<dyn FnMut()>);
        let req = request.clone();
        let upgrade_failure = Rc::clone(&failure);
        let canceled = Rc::clone(&settled);
        let upgrade = Closure::wrap(Box::new(move || {
            if *canceled.borrow() {
                if let Some(tx) = req.transaction() {
                    let _ = tx.abort();
                }
                return;
            }
            let result = (|| -> Result<(), String> {
                let db: IdbDatabase = req.result().map_err(err)?.dyn_into().map_err(err)?;
                for (name, keys) in [
                    ("messages", &["scope", "sequence"][..]),
                    ("pending_messages", &["account", "scope", "nonce"][..]),
                    ("message_nonces", &["scope", "nonce"][..]),
                ] {
                    if !db.object_store_names().contains(name) {
                        let params = IdbObjectStoreParameters::new();
                        let paths = Array::new();
                        for key in keys {
                            paths.push(&JsValue::from_str(key));
                        }
                        params.set_key_path(&paths);
                        db.create_object_store_with_optional_parameters(name, &params)
                            .map_err(err)?;
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                *upgrade_failure.borrow_mut() = Some(e);
                if let Some(tx) = req.transaction() {
                    let _ = tx.abort();
                }
            }
        }) as Box<dyn FnMut()>);
        request.set_onsuccess(Some(ok.as_ref().unchecked_ref()));
        request.set_onerror(Some(fail.as_ref().unchecked_ref()));
        request.set_onblocked(Some(blocked.as_ref().unchecked_ref()));
        request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
        callbacks = Some((ok, fail, blocked, upgrade));
    });
    let (success, error, blocked, upgrade) = callbacks.ok_or("missing open callbacks")?;
    let _guard = OpenHandlers {
        request,
        _success: success,
        _error: error,
        _blocked: blocked,
        _upgrade: upgrade,
        settled,
    };
    let result = promise.await.map_err(err);
    if let Some(e) = failure.borrow_mut().take() {
        return Err(e);
    }
    result
}

impl Database {
    pub async fn open(name: &str, reset: bool) -> Result<Self, String> {
        let factory = web_sys::window()
            .ok_or("Window unavailable")?
            .indexed_db()
            .map_err(err)?
            .ok_or("IndexedDB unavailable")?;
        if reset {
            open_request(factory.delete_database(name).map_err(err)?, name).await?;
        }
        let db: IdbDatabase = open_request(factory.open_with_u32(name, 2).map_err(err)?, name)
            .await?
            .dyn_into()
            .map_err(err)?;
        let close = db.clone();
        let version_change = Closure::wrap(Box::new(move || close.close()) as Box<dyn FnMut()>);
        db.set_onversionchange(Some(version_change.as_ref().unchecked_ref()));
        Ok(Self {
            db,
            _version_change: version_change,
        })
    }
    pub async fn latest(&self, scope: &str) -> Result<i64, String> {
        let tx = Transaction::new(&self.db, &["messages"], false, 1_000_000_i64)?;
        let request = latest_request(&tx.store("messages")?, scope)?;
        tx.on(request, move |v, result| {
            if let Some(c) = cursor(v)? {
                let row: StoredRow = decode(&c.value().map_err(err)?)?;
                validate(&row.row)?;
                *result = row.row.sequence.max(1_000_000);
            }
            Ok(())
        });
        tx.finish().await
    }
    pub async fn read(&self, scope: &str, start: i64, end: i64) -> Result<Vec<Row>, String> {
        if start < 1 || end > MAX_SAFE || start > end || end - start > 60 {
            return Err("invalid IndexedDB range".into());
        }
        if start == end {
            return Ok(Vec::new());
        }
        let tx = Transaction::new(&self.db, &["messages"], false, Vec::<Row>::new())?;
        let request = tx
            .store("messages")?
            .open_cursor_with_range(&JsValue::from(key_range(scope, start, end, true)?))
            .map_err(err)?;
        let scope = scope.to_owned();
        let mut bytes = 0;
        tx.on(request, move |v, rows| {
            if let Some(c) = cursor(v)? {
                let row: StoredRow = decode(&c.value().map_err(err)?)?;
                validate(&row.row)?;
                if row.scope != scope || !(start..end).contains(&row.row.sequence) {
                    return Err("IndexedDB scope/range mismatch".into());
                }
                bytes += row.row.payload.len();

                if rows.len() >= 60 || bytes > MAX_PAGE_BYTES {
                    return Err("IndexedDB page limit exceeded".into());
                }
                rows.push(row.row);
                c.continue_().map_err(err)?;
            }
            Ok(())
        });
        tx.finish().await
    }
    pub async fn write(
        &self,
        scope: &str,
        rows: Vec<Row>,
        insert_only: bool,
    ) -> Result<(), String> {
        if rows.len() > 60 || rows.iter().map(|r| r.payload.len()).sum::<usize>() > MAX_PAGE_BYTES {
            return Err("IndexedDB page limit exceeded".into());
        }
        for row in &rows {
            validate(row)?;
        }
        let tx = Transaction::new(&self.db, &["messages"], true, ())?;
        let store = tx.store("messages")?;
        for row in rows {
            let key = encode(&(scope, row.sequence))?;
            let value = encode(&StoredRow {
                scope: scope.to_owned(),
                row,
            })?;
            if insert_only {
                let request = store.get(&key).map_err(err)?;
                let store = store.clone();
                tx.on(request, move |existing, _| {
                    if existing.is_undefined() {
                        store.add(&value).map_err(err)?;
                    }
                    Ok(())
                });
            } else {
                store.put(&value).map_err(err)?;
            }
        }
        tx.finish().await
    }
    pub async fn put_pending(&self, row: PendingRow) -> Result<(), String> {
        bounded(&row.payload)?;
        let tx = Transaction::new(&self.db, &["pending_messages"], true, ())?;
        let store = tx.store("pending_messages")?;
        let request = store
            .get(&encode(&(&row.account, &row.scope, &row.nonce))?)
            .map_err(err)?;
        tx.on(request, move |v, _| {
            if !v.is_undefined() {
                let previous: PendingRow = decode(&v)?;
                if previous.payload != row.payload {
                    return Err("Pending nonce reused with different payload".into());
                }
            }
            store.put(&encode(&row)?).map_err(err)?;
            Ok(())
        });
        tx.finish().await
    }
    pub async fn pending(
        &self,
        account: &str,
        after: &str,
    ) -> Result<(Vec<PendingRow>, String), String> {
        let lower = if after.is_empty() {
            encode(&[account])?
        } else {
            let key: (String, String, String) =
                serde_json::from_str(after).map_err(|e| e.to_string())?;
            if key.0 != account {
                return Err("pending cursor account mismatch".into());
            }
            encode(&key)?
        };
        let upper = Array::new();
        upper.push(&JsValue::from_str(account));
        upper.push(&Array::new());
        let range = IdbKeyRange::bound_with_lower_open_and_upper_open(&lower, &upper, true, true)
            .map_err(err)?;
        let tx = Transaction::new(
            &self.db,
            &["pending_messages"],
            false,
            (Vec::<PendingRow>::new(), after.to_owned()),
        )?;
        let request = tx
            .store("pending_messages")?
            .open_cursor_with_range(&range)
            .map_err(err)?;
        let account = account.to_owned();
        tx.on(request, move |v, result| {
            if let Some(c) = cursor(v)? {
                let row: PendingRow = decode(&c.value().map_err(err)?)?;
                bounded(&row.payload)?;
                if row.account != account {
                    return Err("pending account mismatch".into());
                }
                let key: (String, String, String) = decode(&c.key().map_err(err)?)?;
                let (rows, after) = result;
                *after = serde_json::to_string(&key).map_err(|e| e.to_string())?;
                rows.push(row);
                if rows.len() < 16 {
                    c.continue_().map_err(err)?;
                }
            }
            Ok(())
        });
        tx.finish().await
    }
    pub async fn send(
        &self,
        scope: &str,
        nonce: &str,
        body: String,
        canonical: super::super::domain::ChatMessageItem,
    ) -> Result<String, String> {
        bounded(&body)?;
        bounded(&serde_json::to_string(&canonical).map_err(|e| e.to_string())?)?;
        let tx = Transaction::new(
            &self.db,
            &["messages", "message_nonces"],
            true,
            String::new(),
        )?;
        let messages = tx.store("messages")?;
        let nonces = tx.store("message_nonces")?;
        let lookup = nonces.get(&encode(&(scope, nonce))?).map_err(err)?;
        let scope = scope.to_owned();
        let nonce = nonce.to_owned();
        tx.chain(lookup, move |v, result| {
            if !v.is_undefined() {
                let previous: NonceRow = decode(&v)?;
                if previous.body != body {
                    return Err("Nonce reused with different payload".into());
                }
                bounded(&previous.payload)?;
                *result = previous.payload;
                return Ok(None);
            }
            let request = latest_request(&messages, &scope)?;
            let messages = messages.clone();
            let nonces = nonces.clone();
            let scope = scope.clone();
            let nonce = nonce.clone();
            let body = body.clone();
            // Nested callback needs owned canonical data until the latest-key request fires.
            let canonical = canonical.clone();
            Ok(Some((
                request,
                Box::new(move |v, result| {
                    let latest = if let Some(c) = cursor(v)? {
                        let row: StoredRow = decode(&c.value().map_err(err)?)?;
                        validate(&row.row)?;
                        row.row.sequence.max(1_000_000)
                    } else {
                        1_000_000
                    };
                    let sequence = latest + 1;
                    let nonce_id = serde_json::from_value(serde_json::Value::String(nonce.clone()))
                        .map_err(|e| e.to_string())?;
                    let dto = super::super::MessageDto {
                        nonce: Some(nonce_id),
                        version: 1,
                        sequence,
                        revision: 1,
                        message: canonical.clone(),
                    };
                    let payload = serde_json::to_string(&dto).map_err(|e| e.to_string())?;
                    let row = Row {
                        sequence,
                        id: dto.message.id,
                        revision: 1,
                        version: 1,
                        tombstone: 0,
                        payload: payload.clone(),
                    };
                    validate(&row)?;
                    messages
                        .add(&encode(&StoredRow {
                            scope: scope.clone(),
                            row,
                        })?)
                        .map_err(err)?;
                    nonces
                        .add(&encode(&NonceRow {
                            scope: scope.clone(),
                            nonce: nonce.clone(),
                            body: body.clone(),
                            payload: payload.clone(),
                        })?)
                        .map_err(err)?;
                    *result = payload;
                    Ok(())
                }),
            )))
        });
        tx.finish().await
    }
    pub async fn promote(
        &self,
        account: &str,
        scope: &str,
        nonce: &str,
        row: Row,
    ) -> Result<(), String> {
        validate(&row)?;
        let tx = Transaction::new(&self.db, &["messages", "pending_messages"], true, ())?;
        tx.store("messages")?
            .put(&encode(&StoredRow {
                scope: scope.to_owned(),
                row,
            })?)
            .map_err(err)?;
        tx.store("pending_messages")?
            .delete(&encode(&(account, scope, nonce))?)
            .map_err(err)?;
        tx.finish().await
    }
}

pub(super) fn startup_options() -> Result<super::StartupOptions, String> {
    let search = web_sys::window()
        .ok_or("Window unavailable")?
        .location()
        .search()
        .map_err(err)?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).map_err(err)?;
    let flag = |name: &str| -> Result<bool, String> {
        match params.get(name).as_deref() {
            None | Some("0" | "false") => Ok(false),
            Some("" | "1" | "true") => Ok(true),
            Some(_) => Err(format!(
                "Invalid {name}: expected an empty flag, true/false, or 1/0"
            )),
        }
    };
    let namespace = params.get("data-dir").unwrap_or_else(|| "default".into());
    if namespace.is_empty() || namespace.encode_utf16().count() > 256 {
        return Err("Invalid data-dir namespace length".into());
    }
    Ok(super::StartupOptions {
        namespace,
        reset_client: flag("reset-client")?,
        reset_server: flag("reset-server")?,
    })
}
pub(super) async fn delay(milliseconds: i32) -> Result<(), String> {
    let window = web_sys::window().ok_or("Window unavailable")?;
    let mut callback = None;
    let mut timer = None;
    let promise = Promise::new(&mut |resolve, reject| {
        let done = Closure::wrap(Box::new(move || {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        }) as Box<dyn FnMut()>);
        match window.set_timeout_with_callback_and_timeout_and_arguments_0(
            done.as_ref().unchecked_ref(),
            milliseconds,
        ) {
            Ok(id) => timer = Some(id),
            Err(e) => {
                let _ = reject.call1(&JsValue::UNDEFINED, &e);
            }
        }
        callback = Some(done);
    });
    struct Timer {
        window: web_sys::Window,
        id: Option<i32>,
        _callback: Option<Closure<dyn FnMut()>>,
    }
    impl Drop for Timer {
        fn drop(&mut self) {
            if let Some(id) = self.id {
                self.window.clear_timeout_with_handle(id);
            }
        }
    }
    let _guard = Timer {
        window,
        id: timer,
        _callback: callback,
    };
    promise.await.map_err(err)?;
    Ok(())
}

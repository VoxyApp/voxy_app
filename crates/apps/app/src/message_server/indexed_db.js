// Values remain JSON strings: Rust u64 conversation IDs never pass through JS numbers.
// Database name and row scope both carry v1; this is a demo tenant/account only.
export function startupOptions(search) {
  const query = new URLSearchParams(
    search ?? globalThis.location?.search ?? "",
  );
  const flag = (name) => {
    if (!query.has(name)) return false;
    const value = query.get(name);
    if (value === "" || value === "1" || value === "true") return true;
    if (value === "0" || value === "false") return false;
    throw new Error(
      `Invalid ${name}: expected an empty flag, true/false, or 1/0`,
    );
  };
  const namespace = query.get("data-dir") ?? "default";
  if (!namespace.length || namespace.length > 256)
    throw new Error("Invalid data-dir namespace length");
  return JSON.stringify({
    namespace,
    reset_client: flag("reset-client"),
    reset_server: flag("reset-server"),
  });
}

export function delay(milliseconds) {
  return new Promise((resolve) => setTimeout(resolve, milliseconds));
}

export function openDatabase(name, reset) {
  if (!globalThis.indexedDB)
    return Promise.reject(new Error("IndexedDB unavailable"));
  const open = () =>
    new Promise((resolve, reject) => {
      const request = indexedDB.open(name, 1);
      let failed = false;
      request.onupgradeneeded = () => {
        request.result.createObjectStore("messages", {
          keyPath: ["scope", "sequence"],
        });
      };
      request.onblocked = () => {
        failed = true;
        reject(new Error(`IndexedDB open blocked: ${name}; close other tabs`));
      };
      request.onerror = () =>
        reject(request.error ?? new Error(`IndexedDB open failed: ${name}`));
      request.onsuccess = () => {
        const db = request.result;
        if (failed) {
          db.close();
          return;
        }
        db.onversionchange = () => db.close();
        resolve(db);
      };
    });
  if (!reset) return open();
  return new Promise((resolve, reject) => {
    const request = indexedDB.deleteDatabase(name);
    request.onblocked = () =>
      reject(new Error(`IndexedDB reset blocked: ${name}; close other tabs`));
    request.onerror = () =>
      reject(request.error ?? new Error(`IndexedDB reset failed: ${name}`));
    request.onsuccess = resolve;
  }).then(open);
}

export const MAX_PAYLOAD_BYTES = 256 * 1024;
export const MAX_PAGE_BYTES = 4 * 1024 * 1024;
const MAX_ROWS = 60;
const encoder = new TextEncoder();
function validateRows(rows) {
  if (!Array.isArray(rows) || rows.length > MAX_ROWS)
    throw new Error("IndexedDB page exceeds message limit");
  let bytes = 0;
  for (const row of rows) {
    if (
      !row ||
      !Number.isInteger(row.sequence) ||
      row.sequence < 1 ||
      row.sequence > 1000000 ||
      typeof row.payload !== "string" ||
      row.payload.length > MAX_PAYLOAD_BYTES ||
      typeof row.id !== "string" ||
      !Number.isSafeInteger(row.revision) ||
      row.revision < 1 ||
      row.version !== 1 ||
      row.tombstone !== 0
    )
      throw new Error("Invalid IndexedDB row metadata");
    const size = encoder.encode(row.payload).byteLength;
    bytes += size;
    if (size > MAX_PAYLOAD_BYTES || bytes > MAX_PAGE_BYTES)
      throw new Error("IndexedDB payload/page exceeds byte limit");
  }
}

// A request's success is NOT a commit acknowledgement. Resolve only on tx.complete.
export function readRange(db, scope, start, end) {
  return new Promise((resolve, reject) => {
    if (
      typeof scope !== "string" ||
      !Number.isInteger(start) ||
      !Number.isInteger(end) ||
      start < 1 ||
      end > 1000001 ||
      start > end ||
      end - start > MAX_ROWS
    ) {
      reject(new Error("Invalid IndexedDB range"));
      return;
    }
    if (start === end) {
      resolve("[]");
      return;
    }
    const tx = db.transaction("messages", "readonly");
    // Cursor iteration avoids materializing an entire unbounded getAll page.
    const request = tx
      .objectStore("messages")
      .openCursor(IDBKeyRange.bound([scope, start], [scope, end], false, true));
    const rows = [];
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) return;
      try {
        if (
          cursor.value.scope !== scope ||
          cursor.value.sequence < start ||
          cursor.value.sequence >= end
        )
          throw new Error("IndexedDB scope/range mismatch");
        rows.push(cursor.value);
        validateRows(rows);
        cursor.continue();
      } catch (error) {
        tx.abort();
        reject(error);
      }
    };
    tx.oncomplete = () => resolve(JSON.stringify(rows));
    tx.onabort = () => reject(tx.error ?? new Error("IndexedDB read aborted"));
    tx.onerror = () => {}; // The abort path owns rejection, including request failures.
  });
}

// Insert-only is used by L3: concurrent tabs must agree on the first committed ID.
export function writeRange(db, scope, rowsJson, insertOnly) {
  // Bound the bridge envelope before JSON.parse (payload escaping is at most 6x).
  if (
    typeof rowsJson !== "string" ||
    rowsJson.length > MAX_PAGE_BYTES * 6 + 65536
  )
    throw new Error("IndexedDB bridge envelope too large");
  const rows = JSON.parse(rowsJson);
  validateRows(rows);
  return new Promise((resolve, reject) => {
    const tx = db.transaction("messages", "readwrite");
    tx.oncomplete = () => resolve();
    tx.onabort = () => reject(tx.error ?? new Error("IndexedDB write aborted"));
    tx.onerror = () => {};
    const store = tx.objectStore("messages");
    try {
      for (const row of rows) {
        const value = { ...row, scope };
        if (!insertOnly) {
          store.put(value);
          continue;
        }
        const request = store.get([scope, row.sequence]);
        request.onsuccess = () => {
          try {
            if (request.result === undefined) store.add(value);
          } catch (error) {
            tx.abort();
            reject(error);
          }
        };
      }
    } catch (error) {
      tx.abort();
      reject(error);
    }
  });
}

export function closeDatabase(db) {
  db.close();
}

// Browser: await (await import('/path/to/indexed_db.test.mjs')).runIndexedDbTests()
// Node (no packages): checks query flags; persistence tests require real IndexedDB.
import {
  startupOptions,
  openDatabase,
  readRange,
  writeRange,
  closeDatabase,
  MAX_PAYLOAD_BYTES,
  MAX_PAGE_BYTES,
} from "./indexed_db.js";

function check(condition, message) {
  if (!condition) throw new Error(message);
}

export async function runIndexedDbTests() {
  const options = JSON.parse(
    startupOptions("?reset-client&reset-server=false&data-dir=a%2Fb"),
  );
  check(
    options.reset_client &&
      !options.reset_server &&
      options.namespace === "a/b",
    "query flags",
  );
  check(
    !JSON.parse(startupOptions("?reset-client=0")).reset_client,
    "false query flag",
  );
  for (const search of ["?reset-client=oops", "?data-dir="]) {
    let rejected = false;
    try {
      startupOptions(search);
    } catch {
      rejected = true;
    }
    check(rejected, `invalid options must reject: ${search}`);
  }
  if (!globalThis.indexedDB)
    return "PASS query tests; SKIP persistence: real IndexedDB unavailable";
  const prefix = `voxy.browser-test.${Date.now()}.${Math.random()}`;
  const clientName = `${prefix}:client`,
    serverName = `${prefix}:server`;
  let client, server;
  const row = (sequence, payload) => ({
    sequence,
    payload,
    id: "00000000-0000-4000-8000-000000000001",
    revision: 1,
    version: 1,
    tombstone: 0,
  });
  const rows = JSON.stringify([row(10, "original")]);
  const read = (db, scope = "chat:18446744073709551615") =>
    readRange(db, scope, 1, 11).then(JSON.parse);
  try {
    client = await openDatabase(clientName, true);
    server = await openDatabase(serverName, true);
    await writeRange(server, "chat:18446744073709551615", rows, true);
    check(
      (await read(server))[0].payload === "original",
      "write resolves after committed read",
    );
    await Promise.all([
      writeRange(
        server,
        "chat:18446744073709551615",
        JSON.stringify([row(10, "loser")]),
        true,
      ),
      writeRange(server, "chat:18446744073709551615", rows, true),
    ]);
    check(
      (await read(server))[0].payload === "original",
      "insert-only identity stability",
    );
    check(
      (await read(server, "chat:18446744073709551614")).length === 0,
      "u64 scope isolation",
    );
    check(
      (await read(server, "channel:1:1")).length === 0,
      "conversation kind isolation",
    );
    check((await read(client)).length === 0, "client/server isolation");
    await writeRange(client, "chat:18446744073709551615", rows, false);
    closeDatabase(client);
    client = await openDatabase(clientName, true);
    check(
      (await read(client)).length === 0 && (await read(server)).length === 1,
      "reset-client preserves server",
    );
    closeDatabase(server);
    server = await openDatabase(serverName, false);
    check((await read(server))[0].payload === "original", "reopen persistence");
    // Invalid batches must reject without committing any rows.
    let rejected = false;
    try {
      await writeRange(
        server,
        "abort",
        JSON.stringify([row(2, "must roll back"), row(null, "bad key")]),
        false,
      );
    } catch {
      rejected = true;
    }
    check(
      rejected && (await read(server, "abort")).length === 0,
      "abort is not an acknowledgement",
    );
    for (const badRows of [
      [row(1, "x".repeat(MAX_PAYLOAD_BYTES + 1))],
      [row(1, "я".repeat(MAX_PAYLOAD_BYTES / 2 + 1))],
      Array.from({ length: 17 }, (_, i) =>
        row(i + 1, "x".repeat(MAX_PAGE_BYTES / 16)),
      ),
      Array.from({ length: 61 }, (_, i) => row(i + 1, "x")),
      [{ ...row(1, "x"), tombstone: 1 }],
      [{ ...row(1, "x"), version: 2 }],
    ]) {
      let failed = false;
      try {
        await writeRange(server, "limits", JSON.stringify(badRows), false);
      } catch {
        failed = true;
      }
      check(failed, "payload/page/metadata limit must reject");
    }
    await new Promise((resolve) => {
      const tx = server.transaction("messages", "readwrite");
      tx.objectStore("messages").put({
        ...row(1, "must roll back"),
        scope: "tx-abort",
      });
      tx.onabort = resolve;
      tx.abort();
    });
    check(
      (await read(server, "tx-abort")).length === 0,
      "aborted transaction rolls back queued writes",
    );
    // Bypass the bridge to simulate an oversized corrupt IndexedDB row.
    await new Promise((resolve, reject) => {
      const tx = server.transaction("messages", "readwrite");
      tx.objectStore("messages").put({
        ...row(1, "x".repeat(MAX_PAYLOAD_BYTES + 1)),
        scope: "corrupt",
      });
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
    let corruptRejected = false;
    try {
      await read(server, "corrupt");
    } catch {
      corruptRejected = true;
    }
    check(corruptRejected, "oversized corrupt read must reject");
    closeDatabase(server);
    server = await openDatabase(serverName, true);
    check((await read(server)).length === 0, "reset-server clears history");
  } finally {
    if (client) closeDatabase(client);
    if (server) closeDatabase(server);
    await Promise.all(
      [clientName, serverName].map(
        (name) =>
          new Promise((resolve, reject) => {
            const request = indexedDB.deleteDatabase(name);
            request.onsuccess = resolve;
            request.onerror = () => reject(request.error);
            request.onblocked = () => reject(new Error("test cleanup blocked"));
          }),
      ),
    );
  }
  return "PASS query, commit, rollback, persistence, reset, scope and concurrent insert tests";
}

if (globalThis.process?.versions?.node) console.log(await runIndexedDbTests());

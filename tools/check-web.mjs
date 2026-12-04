import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { connectRuntime } from "../web/runtime.mjs";

const wasm = await readFile(new URL("../web/runtime.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm);
const run = connectRuntime(instance.exports);

function ok(command, payload) {
  const snapshot = run(command, payload);
  assert.equal(snapshot.ok, true, snapshot.message);
  return snapshot;
}

function checkLabel(snapshot, expected) {
  assert.ok(snapshot.views.some((view) => view.role === "text" && view.text === expected), JSON.stringify(snapshot));
  assert.ok(snapshot.views.some((view) => view.role === "button" && view.text === "Increment"));
}

async function loadFixture(name) {
  const [apk, spec] = await Promise.all([
    readFile(new URL("../web/fixtures/" + name + ".apk", import.meta.url)),
    readFile(new URL("../fixtures/" + name + "/expected.json", import.meta.url), "utf8").then(JSON.parse),
  ]);
  const loaded = ok("load", apk);
  assert.equal(loaded.package, spec.package);
  assert.equal(loaded.activity, spec.activity);
  assert.equal(loaded.dexVersion, spec.dexVersion);
  return { apk, spec };
}

function checkScenario(spec) {
  for (const { action, ms, label, pending } of spec.scenario) {
    const snapshot = ok(action, ms);
    checkLabel(snapshot, label);
    if (pending !== undefined) assert.equal(snapshot.pendingCallbacks, pending, action);
  }
}

const bad = run("load", Uint8Array.from([1, 2, 3]));
assert.equal(bad.ok, false);
assert.equal(bad.kind, "malformed");

const { spec: counter } = await loadFixture("counter");
assert.equal(ok("probe").probe, counter.staticProbe);
checkScenario(counter);

const { apk, spec: storage } = await loadFixture("storage");
checkScenario(storage);
ok("load", apk);
assert.equal(run("restore").ok, false);
checkLabel(ok("launch"), "Count: 0");
ok("tap");
const saved = ok("save");
assert.equal(saved.checkpointSaved, true);
assert.equal(saved.pendingCallbacks, 1);
const completed = ok("advance", 4000);
checkLabel(completed, "Count: 1");
const restored = ok("restore");
assert.deepEqual(restored, saved);
assert.deepEqual(ok("advance", 4000), completed);

ok("restore");
checkLabel(ok("launch"), "Count: 0");
const cancelled = ok("advance", 4000);
assert.equal(cancelled.nowMs, completed.nowMs);
assert.equal(cancelled.pendingCallbacks, 0);
checkLabel(cancelled, "Count: 0");

ok("restore");
ok("tap");
assert.equal(ok("advance", 3999).pendingCallbacks, 2);
const together = ok("advance", 1);
assert.equal(together.pendingCallbacks, 0);
checkLabel(together, "Count: 2");

console.log("Wasm matched both APK fixtures, replayed a checkpoint, and verified callback delivery, restart and stored state.");

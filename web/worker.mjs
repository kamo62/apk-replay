import { connectRuntime } from "./runtime.mjs";

try {
  const response = await fetch(new URL("./runtime.wasm", import.meta.url));
  if (!response.ok) {
    throw new Error("Build runtime.wasm first with tools/build-web.sh.");
  }
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
  const run = connectRuntime(instance.exports);

  self.onmessage = ({ data }) => {
    try {
      self.postMessage({ command: data.command, snapshot: run(data.command, data.payload) });
    } catch (error) {
      self.postMessage({
        command: data.command,
        snapshot: { ok: false, kind: "host", message: error.message },
      });
    }
  };
  self.postMessage({ ready: true });
} catch (error) {
  self.postMessage({ fatal: error.message });
}

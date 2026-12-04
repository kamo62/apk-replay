/** Attach the same Rust/WebAssembly exports for a browser worker or Node smoke check. */
export function connectRuntime(exports) {
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const { memory } = exports;
  const commands = {
    load: exports.rt_load,
    probe: exports.rt_probe,
    launch: exports.rt_launch,
    tap: exports.rt_tap,
    advance: exports.rt_advance,
    save: exports.rt_save,
    restore: exports.rt_restore,
  };

  return (command, payload) => {
    if (!Object.hasOwn(commands, command)) {
      throw new Error("Unknown runtime command.");
    }
    if (command === "load") {
      const input = new Uint8Array(payload);
      const pointer = exports.rt_input_reserve(input.byteLength);
      if (!pointer && input.byteLength) {
        throw new Error("The APK is too large for this runtime.");
      }
      new Uint8Array(memory.buffer, pointer, input.byteLength).set(input);
    }

    const status = command === "advance" ? commands.advance(payload) : commands[command]();
    const response = new Uint8Array(
      memory.buffer,
      exports.rt_output_ptr(),
      exports.rt_output_len(),
    );
    const snapshot = JSON.parse(decoder.decode(response));
    if (snapshot.ok !== (status === 0)) {
      throw new Error("Runtime status and response disagree.");
    }
    return snapshot;
  };
}

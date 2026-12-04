# Browser and automation

**App view** shows the text and button created by the app. **Execution trace** shows package metadata, the static probe result and the actions taken. **Virtual device** shows the clock and pending callback count and owns the step, save and restore controls. A missing module or unsupported operation appears in the status and trace. APK bytes and execution state stay in the local browser session.

## How the UI calls Rust

1. The page loads the bundled counter APK or reads a chosen file into an ArrayBuffer. It transfers those bytes to a module Worker. The sample APK and the built runtime.wasm are static files from the same local server.
2. The worker instantiates the Rust WebAssembly library and calls the functions below. The package is held by Rust after a successful load.
3. The page draws the returned view snapshot with DOM text nodes and buttons. A click sends the tap command to the worker. Rust invokes the app's registered listener and returns the resulting snapshot. The page displays it.
4. Restart creates a fresh activity from the loaded package, clears the prior process's callbacks and keeps applied preferences. The simple counter returns to zero because its count lived in the process. The storage fixture reads its count from the preferences.
5. Save captures the clock, the queue, the active interpreter heap and the stored preferences in one in-memory checkpoint. Restore reinstates all of it, including the original Runnable references. Running the same next command produces the same state. Try a process restart instead and the waiting Runnable is discarded. The checkpoint belongs to the loaded package and is discarded on the next load.

~~~text
APK bytes -> page -> Worker -> Rust APK loader and DEX interpreter
                                        |
UI actions <- view snapshots <- Android View and Activity behaviour
~~~

| ABI | Meaning |
| --- | --- |
| rt_input_reserve(length) | Allocate the input slice and return its address in Wasm memory. |
| rt_load() | Read the buffered APK and return package and launcher metadata. |
| rt_probe() | Run the sample's static integer method in DEX and return its value. |
| rt_launch() | Start a fresh process for the activity, with the package preferences retained. |
| rt_advance(ms) | Move virtual time forward and execute callbacks due by that time. |
| rt_save(), rt_restore() | Capture and reinstate a reusable checkpoint. |
| rt_tap() | Invoke the supported button's click listener and return the updated snapshot. |
| rt_output_ptr(), rt_output_len() | Identify the UTF-8 JSON response. The host reads it before issuing another command. |

The ABI returns zero on success and a nonzero value for an error. The page sends one command at a time. WebAssembly memory can grow and move between calls, so the adapter reads a new buffer after each call. The worker sends parsed JSON to the page. A single-button tap suffices for this fixture. Selecting by resource ID and other input commands need a wider Android profile.

## Headless automation

The same core has a native Rust surface. A scenario can call load, probe, launch, tap, advance, save and restore directly and compare the returned state with a checked-in trace. Node exercises the browser's actual WebAssembly bridge without needing a browser session.

If MCP is needed, a thin local server can expose the native scenario commands over stdio. It can accept a supported test APK, launch it, advance or reset the session and inspect the UI snapshot. The engine owns test results and error states. The browser stays useful for replaying the result and inspecting why it differs. MCP is a later integration. [MCP transports](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)

The browser projects an observable View subset into HTML. The comparison checks app text, the effects of callbacks and the persistence of saved values across a restart. The engine-only checkpoint tests step through exact virtual deadlines. Android rendering, touch routing, animation and system dialogs remain emulator or device checks.

# APK Replay

APK Replay is a Rust Android compatibility runtime with a virtual device clock. It loads a supported APK, runs its DEX bytecode and models the Android APIs needed by two original apps. Run it natively for automation or in a browser to interact with the app and step through its state.

The first app shows an ordinary Activity and button listener. The second posts work to an Android Handler, saves an integer to SharedPreferences and reads it back after a process restart. APK Replay can pause at the moment before a pending callback, explore what happens if it runs, then return to the same state and restart the process before it fires.

## Run the browser demo

Install Rust with rustup and use a recent browser with WebAssembly and module workers. Python serves the static files on loopback.

~~~sh
rustup target add wasm32-unknown-unknown
./tools/build-web.sh
python3 -m http.server 4174 --bind 127.0.0.1 --directory web
~~~

Open **http://127.0.0.1:4174** and try both apps.

- **Counter.** Load the counter APK, run the DEX probe and launch the activity. The probe returns 15. Two presses take the count from zero to two. Restarting the process takes it back to zero.
- **Scheduled storage.** Load the storage APK and launch it. Press Increment. The count stays at zero and one callback is pending. Save a checkpoint. Advance 3,999 ms, then 1 ms. The callback runs at 4,000 ms, updates the count to one and saves it. Restart the process and the count stays at one. Restore the checkpoint, restart immediately and advance 4,000 ms. The count stays at zero because that process ended before its callback could run.

The APK is processed locally. This profile covers single-DEX 035 test packages, part of Activity and View, a virtual Handler queue and integer preferences. Split APKs, Compose, native libraries, Binder, WebView and full activity lifecycle compatibility are later work.

## Checks

~~~sh
cargo test --locked
cargo run --locked -- schedule web/fixtures/storage.apk
node tools/check-web.mjs
~~~

[Verification](docs/VERIFICATION.md) covers the sample build, the reference emulator and how to reproduce the same test on both engines. [How Android runs an app](docs/ANDROID.md) explains the parts the project is implementing. [Browser and automation](docs/UI.md) covers the worker and ABI. The [roadmap](ROADMAP.md) describes the next acceptance gates.

The project code and original sample source use the [MIT licence](LICENSE). The Android SDK and reference emulator are separate tools used for verification.

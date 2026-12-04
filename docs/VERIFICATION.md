# Reproduce the first compatibility check

The original samples are [counter.apk](../web/fixtures/counter.apk) and [storage.apk](../web/fixtures/storage.apk). Their Java sources, manifests and expected checkpoints are under [fixtures](../fixtures/).

## Build the fixture

Use JDK 21, Android API 33 and Android SDK Build Tools 35.0.0. Set JAVA_HOME, ANDROID_JAR and ANDROID_BUILD_TOOLS to the installed paths. Build Tools supplies d8, aapt2, zipalign and apksigner. The script compiles the Java source, checks the probe with the JDK, packages the fixture, signs it with a disposable key and verifies the resulting APK signature. A rebuild creates a different signed file. Compare backends with the same build and record its SHA-256. [D8](https://developer.android.com/tools/d8) · [AAPT2](https://developer.android.com/tools/aapt2) · [Apksigner](https://developer.android.com/tools/apksigner)

~~~sh
./tools/build-fixture.sh counter
./tools/build-fixture.sh storage
~~~

## Run both drivers

~~~sh
cargo test --locked
./tools/build-web.sh
node tools/check-web.mjs
~~~

Use a disposable Android 13 / API 33 emulator without Google apps for the Android driver. Ensure that it is booted and unlocked. List devices with adb devices and give the script that emulator serial. The script installs the bundled sample, checks the digest of the APK Android actually installed, and uses UI Automator to find the button and observe the visible labels. [ADB](https://developer.android.com/tools/adb) · [UI Automator](https://developer.android.com/training/testing/other-components/ui-automator)

~~~sh
python3 tools/check-android.py --serial emulator-5554 --fixture counter
python3 tools/check-android.py --serial emulator-5554 --fixture storage
~~~

- **Counter.** Both paths should observe Count: 0, Count: 1, Count: 2 and Count: 0 after relaunch. The DEX probe should return 15, matching the pure-Java calculation in the fixture build.
- **Scheduled storage.** Both paths verify that a queued callback changes and persists the count, that a restart cancels a waiting callback, and that the completed count survives the next restart. The Android driver checks these outcomes with wall-clock waits.
- **Virtual time and replay.** The Wasm test checks that nothing runs at 3,999 ms and that the callback runs at 4,000 ms. Restoring the same checkpoint and replaying those steps must reproduce the same snapshot. Restarting from the checkpoint instead drops the pending callback and leaves the old stored value. The virtual time and checkpoint guarantees apply to APK Replay.

The reference used Android SDK API 33 build fingerprint Android/sdk_phone64_arm64/emulator64_arm64:13/TE1A.220922.034/10940250:userdebug/test-keys. The emulator and SDK are tools installed separately from this repo. The test records the exact installed APK digest before comparing.

A label difference, a failed bytecode operation or an unsupported feature fails the applicable check. This leaves pixel parity, the full Android scheduler, crash consistency during a real disk write and hardware behaviour outside the result.

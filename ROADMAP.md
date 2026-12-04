# Roadmap

APK Replay is a deterministic Android test runtime for apps a team owns. It aims to reproduce Android behaviour across the app, bytecode interpreter, main message queue, lifecycle and local data. The browser lets you checkpoint an app mid-flow and try two futures from the same state. Stock Android anchors the meaning of outcomes the two environments share.

| Stage | Work | Completion check |
| --- | --- | --- |
| Initial runtime | Run two signed APKs with real DEX code. Load one Activity, route View callbacks, step a Handler queue, retain integer preferences across process restarts and restore one checkpoint. | Compare each installed APK digest with the Rust fixture. Match app-visible outcomes on API 33. Check both outcomes when branching before a callback, including the stored value after each restart. |
| Next 8–12 hours | Add a two-activity fixture using compiled layouts, resources, explicit intents and saved state. Introduce a shared scenario format and an adapter for comparing both runtimes. | Run the same navigation and rotation cases against both backends. Verify that navigation, callbacks and saved state agree. Deliberately change an expected value and require the report to identify the first divergent step. |
| Runtime coverage | Model the relevant lifecycle, back stack, main queue and storage APIs for a small corpus of owned Java/View apps. Add tagged timers, text entry, resource IDs and a package-scoped filesystem. | Run each scenario ten times from clean state. Compare the event order, UI state and saved data with Android. Return the unsupported class, method and bytecode location on a coverage gap. |
| Device simulation | Add serialisable checkpoints, history with multiple branches, and scripted time, battery and connectivity inputs. Explore process death at queued operations, delayed callbacks and repeated launch. | Replay a saved case in native Rust and Wasm and obtain the same trace. Compare repeatable process and storage outcomes with stock Android. |
| Automation | Publish a headless scenario command. Add a local MCP adapter for launch, advance, restart, checkpoint and inspect. | Direct and MCP runs produce the same verdict from the same APK and scenario. Keep an explicit capability profile for fixtures requiring AndroidX, JNI or real services. |

The project source is MIT. Use original synthetic fixtures and published Android documentation. Run the reference emulator separately. Use full Android for hardware, rendering and platform-specific acceptance tests.

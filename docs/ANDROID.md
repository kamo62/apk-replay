# How Android runs the app

An APK is the Android app package. It contains a manifest, one or more DEX files with compiled app code, and optional resources, assets and native libraries. The packaged manifest is binary XML. It names the package and activities, and its intent filters tell Android which activity the launcher should open. APK signing is part of Android installation. The Rust runner uses the package as local test input and reads an explicitly bounded subset of it. [Android app fundamentals](https://developer.android.com/guide/components/fundamentals) · [APK signing](https://source.android.com/docs/security/features/apksigning)

DEX encodes classes, fields, methods, register counts and instructions. ART executes that app code on Android. Instructions can call other DEX methods, construct objects, change fields and invoke framework APIs. The Rust interpreter needs to distinguish calls implemented by the app from the Android APIs the host supplies. A method can do several things before failing, so the interpreter reports the first unsupported operation instead of claiming that the flow passed. [DEX format](https://source.android.com/docs/core/runtime/dex-format) · [Dalvik instruction set](https://source.android.com/docs/core/runtime/dalvik-bytecode)

On Android, the package manager registers the APK and the system launches its activity. The framework delivers lifecycle callbacks. In the counter fixture, onCreate creates a LinearLayout, TextView and Button. The app registers a View.OnClickListener with the button. On a tap, Android dispatches the event to that listener, which increments a DEX field and calls TextView.setText. The browser displays the text produced by that same callback. [Activity lifecycle](https://developer.android.com/guide/components/activities/activity-lifecycle) · [View API](https://developer.android.com/reference/android/view/View)

The storage fixture adds two other parts of Android. A Handler posts a Runnable to the thread's message queue with a due time. Android's main Looper delivers it after that time, when the thread is available. The runner uses a virtual clock and delivers callbacks in due-time order, using registration order for callbacks due together. Advancing the virtual clock makes scheduling observable without a wall-clock wait. [Handler](https://developer.android.com/reference/android/os/Handler) · [Looper](https://developer.android.com/reference/android/os/Looper)

The callback writes a count through SharedPreferences.Editor.apply. Android updates the in-process preferences and writes to disk asynchronously. On the emulator we verify that the preferences survive a force-stop after the callback has completed and the write has had time to reach disk. The Rust model applies the changes to the loaded package's in-memory storage immediately. Restarting the process clears queued callbacks and reconstructs the activity while preserving that store. Loading the APK afresh starts an empty session. The fixture does not model power loss during the asynchronous disk write. [SharedPreferences.Editor](https://developer.android.com/reference/android/content/SharedPreferences.Editor)

On a full device, Android also manages windows, input dispatch, storage, permissions, processes, graphics and system services. Binder carries many requests across process boundaries. JNI loads native binaries built for particular CPU and OS ABIs. Running those parts would involve much more than recognising a DEX instruction or implementing a View method. [Android architecture](https://source.android.com/docs/core/architecture) · [Binder](https://source.android.com/docs/core/architecture/ipc/binder-overview) · [NDK ABIs](https://developer.android.com/ndk/guides/abis)

## The first implementation

| Boundary | Responsibility for the counter |
| --- | --- |
| APK input | Extract the binary manifest and classes.dex and resolve the launcher declared in the package. |
| DEX interpreter | Load the fixture's class and method metadata. Execute the instructions for the integer probe, constructors, onCreate and the click listener. |
| Android API subset | Supply the Activity and View calls the fixture uses. Hold the view tree and listener attachments in the current session. |
| Clock and preferences | Schedule runnable objects, advance virtual time, preserve applied preferences on process restart, and checkpoint those together with the interpreter heap. |
| Browser | Translate the view snapshot to HTML and route a button action back to Rust. |
| Reference Android | Install the same APK bytes on an emulator. Observe labels and button actions with UI Automator. |

For a new example, first compile it with the ordinary Android SDK. Write down the expected checkpoints and confirm them on Android. Then run the same bytes through APK Replay. Where it stops, identify the actual unsupported APK structure, opcode or Android method and add the smallest behaviour needed for that flow. This keeps compatibility tied to real inputs.

use android_runtime_rust::{ErrorKind, Runtime};
use serde_json::Value;

const APK: &[u8] = include_bytes!("../web/fixtures/storage.apk");

#[test]
fn delayed_dex_callback_updates_preferences_at_its_due_time() {
    let mut runtime = Runtime::load(APK).unwrap();
    let expected: Value =
        serde_json::from_str(include_str!("../fixtures/storage/expected.json")).unwrap();
    let loaded = runtime.snapshot();
    for key in ["package", "activity", "dexVersion"] {
        assert_eq!(loaded[key], expected[key]);
    }
    let mut now = 0;
    for step in expected["scenario"].as_array().unwrap() {
        match step["action"].as_str().unwrap() {
            "launch" => runtime.launch().unwrap(),
            "tap" => runtime.tap().unwrap(),
            "advance" => {
                let elapsed = u32::try_from(step["ms"].as_u64().unwrap()).unwrap();
                runtime.advance(elapsed).unwrap();
                now += u64::from(elapsed);
            }
            _ => panic!("unknown scenario step: {step}"),
        }
        let snapshot = runtime.snapshot();
        assert_eq!(snapshot["views"][0]["text"], step["label"]);
        assert_eq!(snapshot["pendingCallbacks"], step["pending"]);
        assert_eq!(snapshot["nowMs"], now);
    }
}

#[test]
fn checkpoint_restores_the_running_app_and_can_replay_or_cancel_the_pending_write() {
    let mut runtime = Runtime::load(APK).unwrap();
    assert_eq!(runtime.save().unwrap_err().kind, ErrorKind::State);
    assert_eq!(runtime.restore().unwrap_err().kind, ErrorKind::State);
    runtime.launch().unwrap();
    runtime.tap().unwrap();
    runtime.advance(1999).unwrap();
    runtime.save().unwrap();
    let checkpoint = runtime.snapshot();

    runtime.advance(2001).unwrap();
    let completed = runtime.snapshot();
    assert_eq!(completed["views"][0]["text"], "Count: 1");
    assert_eq!(completed["pendingCallbacks"], 0);
    runtime.launch().unwrap();
    assert_eq!(runtime.snapshot(), completed);

    runtime.restore().unwrap();
    assert_eq!(runtime.snapshot(), checkpoint);
    runtime.advance(2000).unwrap();
    assert_eq!(runtime.snapshot()["views"][0]["text"], "Count: 0");
    runtime.advance(1).unwrap();
    assert_eq!(runtime.snapshot(), completed);

    runtime.restore().unwrap();
    runtime.launch().unwrap();
    runtime.advance(2001).unwrap();
    let cancelled = runtime.snapshot();
    assert_eq!(cancelled["views"][0]["text"], "Count: 0");
    assert_eq!(cancelled["nowMs"], 4000);
    assert_eq!(cancelled["pendingCallbacks"], 0);

    let mut fresh = Runtime::load(APK).unwrap();
    fresh.launch().unwrap();
    assert_eq!(fresh.snapshot()["nowMs"], 0);
    assert_eq!(fresh.snapshot()["views"][0]["text"], "Count: 0");
    assert_eq!(fresh.snapshot()["checkpointSaved"], false);
}

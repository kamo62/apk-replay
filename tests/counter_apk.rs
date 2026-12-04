use android_runtime_rust::{ErrorKind, Runtime};

const APK: &[u8] = include_bytes!("../web/fixtures/counter.apk");

#[test]
fn signed_counter_apk_runs_both_branches_and_replays_the_view_flow() {
    let mut runtime = Runtime::load(APK).unwrap();
    let loaded = runtime.snapshot();
    assert_eq!(loaded["package"], "dev.apkreplay");
    assert_eq!(loaded["activity"], "dev.apkreplay.CounterActivity");
    assert_eq!(loaded["dexVersion"], "035");
    assert!(loaded["views"].as_array().unwrap().is_empty());
    assert_eq!(runtime.tap().unwrap_err().kind, ErrorKind::State);
    assert_eq!(runtime.probe().unwrap(), 15);

    runtime.launch().unwrap();
    let clean = runtime.snapshot();
    assert_eq!(clean["views"][0]["text"], "Count: 0");
    assert_eq!(clean["views"][1]["text"], "Increment");
    assert_eq!(clean["views"][1]["clickable"], true);
    runtime.tap().unwrap();
    let after_one = runtime.snapshot();
    assert_eq!(after_one["views"][0]["text"], "Count: 1");
    runtime.tap().unwrap();
    let after_two = runtime.snapshot();
    assert_eq!(after_two["views"][0]["text"], "Count: 2");

    for _ in 0..10 {
        runtime.launch().unwrap();
        assert_eq!(runtime.snapshot(), clean);
        runtime.tap().unwrap();
        assert_eq!(runtime.snapshot(), after_one);
        runtime.tap().unwrap();
        assert_eq!(runtime.snapshot(), after_two);
    }
}

#[test]
fn truncated_apk_reports_a_malformed_archive() {
    let error = Runtime::load(&APK[..APK.len() - 1]).err().unwrap();
    assert_eq!(error.kind, ErrorKind::Malformed);
    assert!(error.message.contains("ZIP directory footer"));
}

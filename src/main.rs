use std::env;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use android_runtime_rust::{Runtime, MAX_APK_BYTES};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "Usage: android-runtime-rust <inspect|probe|play|schedule> <apk-path>";
    let [command, apk] = args.as_slice() else {
        return Err(usage.into());
    };
    let command = command.to_str().ok_or(usage)?;
    if !matches!(command, "inspect" | "probe" | "play" | "schedule") {
        return Err(usage.into());
    }
    let mut bytes = Vec::new();
    File::open(Path::new(apk))
        .and_then(|file| {
            file.take((MAX_APK_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("cannot read APK: {error}"))?;
    let mut runtime = Runtime::load(&bytes).map_err(|error| error.as_json().to_string())?;
    let map = |error: android_runtime_rust::Error| error.as_json().to_string();
    match command {
        "inspect" => println!("{}", runtime.snapshot()),
        "probe" => {
            runtime.probe().map_err(map)?;
            println!("{}", runtime.snapshot());
        }
        "play" => {
            runtime.launch().map_err(map)?;
            println!("{}", runtime.snapshot());
            for _ in 0..2 {
                runtime.tap().map_err(map)?;
                println!("{}", runtime.snapshot());
            }
            runtime.launch().map_err(map)?;
            println!("{}", runtime.snapshot());
        }
        "schedule" => {
            runtime.launch().map_err(map)?;
            println!("{}", runtime.snapshot());
            runtime.tap().map_err(map)?;
            runtime.save().map_err(map)?;
            println!("{}", runtime.snapshot());
            runtime.advance(3999).map_err(map)?;
            println!("{}", runtime.snapshot());
            runtime.advance(1).map_err(map)?;
            println!("{}", runtime.snapshot());
            runtime.launch().map_err(map)?;
            println!("{}", runtime.snapshot());
            runtime.restore().map_err(map)?;
            runtime.launch().map_err(map)?;
            runtime.advance(4000).map_err(map)?;
            println!("{}", runtime.snapshot());
        }
        _ => unreachable!("command was validated"),
    }
    Ok(())
}

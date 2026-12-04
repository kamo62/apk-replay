#!/usr/bin/env python3
"""Run the fixture on the explicitly named disposable Android emulator."""
import argparse
import hashlib
import json
import re
import subprocess
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEVICE_XML = "/data/local/tmp/apk-replay-window.xml"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", choices=("counter", "storage"), default="counter")
    parser.add_argument("--adb", default="adb", help="path to Android platform-tools adb")
    parser.add_argument("--serial", required=True, help="serial of a disposable emulator")
    args = parser.parse_args()
    if not re.fullmatch(r"emulator-\d+", args.serial):
        parser.error("use a disposable emulator serial such as emulator-5554")

    fixture = ROOT / f"web/fixtures/{args.fixture}.apk"
    spec = json.loads((ROOT / f"fixtures/{args.fixture}/expected.json").read_text())
    package = spec["package"]
    activity = f"{package}/{spec['activity']}"

    def adb(*command):
        return subprocess.run(
            [args.adb, "-s", args.serial, *command],
            check=True, capture_output=True, timeout=35,
        ).stdout

    def nodes():
        adb("shell", "uiautomator", "dump", DEVICE_XML)
        return list(ET.fromstring(adb("exec-out", "cat", DEVICE_XML)).iter("node"))

    if adb("shell", "getprop", "ro.build.version.sdk").strip() != b"33":
        parser.error("the reference scenario requires an API 33 emulator image")

    adb("install", "-r", str(fixture))
    if b"Success" not in adb("shell", "pm", "clear", package):
        raise RuntimeError("could not clear the synthetic package's data")
    installed = adb("shell", "pm", "path", package).decode().splitlines()
    if len(installed) != 1 or not installed[0].startswith("package:"):
        raise RuntimeError(f"expected one installed APK, got {installed}")
    actual_hash = hashlib.sha256(adb("exec-out", "cat", installed[0].removeprefix("package:"))).hexdigest()
    if actual_hash != hashlib.sha256(fixture.read_bytes()).hexdigest():
        raise RuntimeError("installed APK differs from the browser fixture")
    print(f"APK SHA-256 {actual_hash}", flush=True)
    print("Android fingerprint", adb("shell", "getprop", "ro.build.fingerprint").decode().strip(), flush=True)

    def restart():
        adb("shell", "am", "force-stop", package)
        result = adb("shell", "am", "start", "-W", "-n", activity).decode()
        if "Status: ok" not in result:
            raise RuntimeError(result)

    def check_label(expected):
        current = nodes()
        observed = [node.get("text") for node in current if node.get("package") == package]
        if expected not in observed:
            raise RuntimeError(f"wanted {expected!r}, saw {observed}")
        return current

    def tap(current):
        button = next(
            (node for node in current if node.get("class") == "android.widget.Button"
             and node.get("text", "").casefold() == "increment"),
            None,
        )
        if button is None:
            raise RuntimeError("Increment button is missing")
        left, top, right, bottom = map(int, re.findall(r"\d+", button.get("bounds", "")))
        adb("shell", "input", "tap", str((left + right) // 2), str((top + bottom) // 2))

    if args.fixture == "storage":
        restart()
        current = check_label("Count: 0")
        tap(current)
        time.sleep(4.5)
        current = check_label("Count: 1")
        print("Delayed callback ran and updated Count: 1", flush=True)
        tap(current)
        restart()
        time.sleep(4.5)
        current = check_label("Count: 1")
        print("Restart retained Count: 1 and discarded the pending second callback", flush=True)
        tap(current)
        time.sleep(4.5)
        check_label("Count: 2")
        restart()
        check_label("Count: 2")
        print("Restart retained Count: 2 after the next callback ran", flush=True)
    else:
        current = []
        for checkpoint in spec["scenario"]:
            if checkpoint["action"] == "launch":
                restart()
            elif checkpoint["action"] == "tap":
                tap(current)
            else:
                raise RuntimeError(f"invalid scenario action {checkpoint['action']}")
            current = check_label(checkpoint["label"])
            print(f"{checkpoint['action']} → {checkpoint['label']}", flush=True)


if __name__ == "__main__":
    main()

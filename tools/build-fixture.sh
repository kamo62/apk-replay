#!/bin/sh
set -eu

root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
: "${ANDROID_JAR:?Set ANDROID_JAR to the Android API 33 android.jar}"
: "${ANDROID_BUILD_TOOLS:?Set ANDROID_BUILD_TOOLS to the Android SDK build-tools directory}"
: "${JAVA_HOME:?Set JAVA_HOME to a JDK such as JDK 21}"

name="${1:-counter}"
case "$name" in
    counter) package_path=dev/apkreplay; activity=CounterActivity ;;
    storage) package_path=dev/apkreplay/storage; activity=StorageActivity ;;
    *) printf 'Pass counter or storage.\n' >&2; exit 2 ;;
esac
fixture="$root/fixtures/$name"
build="$(mktemp -d)"
trap 'rm -rf -- "$build"' EXIT
mkdir "$build/classes" "$build/dex"
PATH="$JAVA_HOME/bin:$PATH"
export PATH

javac --release 8 -cp "$ANDROID_JAR" -d "$build/classes" \
    "$fixture/src/$package_path/"*.java
if [ "$name" = counter ]; then
    reference="$(java -cp "$build/classes:$ANDROID_JAR" dev.apkreplay.ProbeReference)"
    test "$reference" = 15
    printf 'Java reference returned %s\n' "$reference"
fi

"$ANDROID_BUILD_TOOLS/d8" --debug --min-api 23 --lib "$ANDROID_JAR" \
    --output "$build/dex" "$build/classes/$package_path/$activity"*.class
"$ANDROID_BUILD_TOOLS/aapt2" link \
    -I "$ANDROID_JAR" --manifest "$fixture/AndroidManifest.xml" \
    --min-sdk-version 23 --target-sdk-version 33 -o "$build/unsigned.apk"
zip -q -j "$build/unsigned.apk" "$build/dex/classes.dex"
"$ANDROID_BUILD_TOOLS/zipalign" -f 4 "$build/unsigned.apk" "$build/aligned.apk"

# The disposable signing key is for this synthetic app only. No key ships with the sample.
APK_FIXTURE_KEY_PASS="$(openssl rand -hex 24)"
export APK_FIXTURE_KEY_PASS
keytool -genkeypair -storetype PKCS12 -keystore "$build/key.p12" \
    -storepass:env APK_FIXTURE_KEY_PASS -alias fixture -keyalg RSA \
    -keysize 2048 -validity 3650 -dname "CN=Synthetic APK Replay Fixture"
"$ANDROID_BUILD_TOOLS/apksigner" sign --ks "$build/key.p12" --ks-key-alias fixture \
    --ks-pass env:APK_FIXTURE_KEY_PASS --out "$build/counter.apk" "$build/aligned.apk"
"$ANDROID_BUILD_TOOLS/apksigner" verify --min-sdk-version 23 "$build/counter.apk"
mkdir -p "$root/web/fixtures"
cp "$build/counter.apk" "$root/web/fixtures/$name.apk"
shasum -a 256 "$root/web/fixtures/$name.apk"

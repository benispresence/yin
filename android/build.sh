#!/usr/bin/env bash
# Builds the wallet for Android into build/yin-wallet.apk. Needs what
# wallet/build.sh needs, Java 17 or newer, and the Android SDK:
#   ANDROID_HOME=/path/to/sdk android/build.sh [--debug]
# with build-tools and the platform android-36 (`sdkmanager "build-tools;36.0.0"
# "platforms;android-36"`). It signs with the key store in KEYSTORE, whose
# password is in KEYSTORE_PASSWORD. Without one, it makes a key store in build/
# for your own phone. Android only takes an update that has the same key.
# --debug lets the tests look into the page.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
sdk=${ANDROID_HOME:?set ANDROID_HOME to the folder of the Android SDK}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$sdk/platforms/android-36/android.jar
java=${JAVA_HOME:+$JAVA_HOME/bin/}
debug=()
name=yin-wallet
if [ "${1:-}" = --debug ]; then debug=(--debug-mode) name=yin-wallet-debug; fi
"$root/wallet/build.sh"
work=$root/build/android
rm -rf "$work"
mkdir -p "$work/assets" "$work/classes" "$work/dex"
cp -R "$root/build/wallet-page" "$work/assets/page"
"$tools/aapt2" compile --dir "$root/android/res" -o "$work/res.zip"
"$tools/aapt2" link ${debug[@]+"${debug[@]}"} -I "$platform" --manifest "$root/android/AndroidManifest.xml" \
    -A "$work/assets" --java "$work/gen" -o "$work/app.apk" "$work/res.zip"
"${java}javac" -Xlint:all,-options -Werror --release 17 -classpath "$platform" -d "$work/classes" \
    $(find "$root/android/java" "$work/gen" -name '*.java')
"$tools/d8" --release --min-api 30 --lib "$platform" --output "$work/dex" $(find "$work/classes" -name '*.class')
(cd "$work/dex" && zip -q "$work/app.apk" classes.dex)
"$tools/zipalign" -f 4 "$work/app.apk" "$work/aligned.apk"
store=${KEYSTORE:-$root/build/own.keystore}
export KEYSTORE_PASSWORD=${KEYSTORE_PASSWORD:-for-my-own-phone}
if [ ! -f "$store" ]; then
    "${java}keytool" -genkeypair -keystore "$store" -storepass:env KEYSTORE_PASSWORD -alias yin -keyalg RSA \
        -keysize 4096 -validity 10000 -dname "CN=Yin Wallet" 2>/dev/null
fi
"$tools/apksigner" sign --ks "$store" --ks-pass env:KEYSTORE_PASSWORD --out "$root/build/$name.apk" "$work/aligned.apk"
rm -f "$root/build/$name.apk.idsig"
echo "the app is $root/build/$name.apk"

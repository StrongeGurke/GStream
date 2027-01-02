#!/usr/bin/env bash
# Builds the signed APKs of an Android release into dist/android/, with their checksums, and checks
# them. Signing is Gradle's own (the GSTREAM_KEYSTORE variables of android/app/build.gradle); this
# only asks for the password, without echo, and keeps it in the environment of this one run.
#
#   GSTREAM_KEYSTORE=/path/outside/gstream-release.p12 scripts/release-android.sh [--new-key]
#
# --new-key makes the key, once in the life of the app: Android takes an update only from the key
# of the installed app. Its certificate is then noted in android/signing-certificate.sha256, and
# every later release has to be signed with that one. Needs what build-android.sh needs.
set -euo pipefail

cd "$(dirname "$0")/.."
: "${GSTREAM_KEYSTORE:?name the keystore file, outside of the repository}"
: "${ANDROID_HOME:?}" "${JAVA_HOME:?}"
alias=gstream
noted=android/signing-certificate.sha256
version=$(sed -n 's/^versionName=//p' android/version.properties)
out=dist/android

[ -z "$(git status --porcelain)" ] || { echo "Uncommitted changes: a release is built from a commit." >&2; exit 1; }
# Windows: the host compiler of the GNU toolchain, and a python3 that isn't the store's stub.
[ ! -d vendor/w64devkit ] || . scripts/env.sh
python3 -c "" 2>/dev/null || { python3() { python "$@"; }; export -f python3; }
tool() { ls "$ANDROID_HOME/build-tools/36.0.0/$1"{,.bat,.exe} 2>/dev/null | head -1 || true; }
apksigner=$(tool apksigner) zipalign=$(tool zipalign)

if [ "${1:-}" = --new-key ]; then
    [ ! -e "$GSTREAM_KEYSTORE" ] || { echo "There is a key already, it is never replaced." >&2; exit 1; }
    [ ! -e "$noted" ] || { echo "$noted names a key: restore that one from the backup instead." >&2; exit 1; }
    read -rsp "New keystore password (12 characters or more): " GSTREAM_KEYSTORE_PASSWORD; echo
    read -rsp "The same again: " again; echo
    [ "$GSTREAM_KEYSTORE_PASSWORD" = "$again" ] || { echo "They differ." >&2; exit 1; }
    [ ${#again} -ge 12 ] || { echo "Too short." >&2; exit 1; }
    unset again
    export GSTREAM_KEYSTORE_PASSWORD
    mkdir -p "$(dirname "$GSTREAM_KEYSTORE")"
    # The certificate is public: no name or address of anybody in it.
    "$JAVA_HOME/bin/keytool" -genkeypair -storetype PKCS12 -keystore "$GSTREAM_KEYSTORE" -alias $alias \
        -keyalg RSA -keysize 4096 -validity 10000 -dname CN=GStream -storepass:env GSTREAM_KEYSTORE_PASSWORD
else
    [ -f "$GSTREAM_KEYSTORE" ] || { echo "No keystore at $GSTREAM_KEYSTORE. Restore it from the backup." >&2; exit 1; }
    read -rsp "Keystore password: " GSTREAM_KEYSTORE_PASSWORD; echo
    export GSTREAM_KEYSTORE_PASSWORD
fi
# A PKCS12 keystore has one password.
export GSTREAM_KEYSTORE GSTREAM_KEY_ALIAS=$alias GSTREAM_KEY_PASSWORD=$GSTREAM_KEYSTORE_PASSWORD

# A wrong password should not show only after the long build.
"$JAVA_HOME/bin/keytool" -list -keystore "$GSTREAM_KEYSTORE" -alias $alias -storepass:env GSTREAM_KEYSTORE_PASSWORD >/dev/null

rm -rf "$out"
mkdir -p "$out"
for abi in arm64-v8a x86_64; do
    ./scripts/build-android.sh release "$abi"
    apk=$out/GStream-android-$version-$abi.apk
    cp android/app/build/outputs/apk/release/app-release.apk "$apk"
    python3 scripts/check-apk.py "$apk" "$abi"
    "$zipalign" -c -P 16 4 "$apk"
    certificate=$("$apksigner" verify --print-certs "$apk" | sed -n 's/.*certificate SHA-256 digest: //p' | tr -d '\r')
    [ -n "$certificate" ] || { echo "$apk isn't signed." >&2; exit 1; }
    [ -e "$noted" ] || echo "$certificate" >"$noted"
    [ "$certificate" = "$(cat "$noted")" ] || {
        echo "$apk is signed with $certificate, not with the key of $noted. No update could install it." >&2
        exit 1
    }
done
(cd "$out" && sha256sum *.apk >SHA256SUMS-android.txt)
unset GSTREAM_KEYSTORE_PASSWORD GSTREAM_KEY_PASSWORD

echo
echo "Built from commit $(git rev-parse HEAD)"
echo "Certificate SHA-256: $(cat "$noted")"
cat "$out/SHA256SUMS-android.txt"

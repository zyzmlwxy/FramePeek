#!/usr/bin/env bash
# Keep Tauri's LAN development server permissions out of the test APK.
set -euo pipefail
cd "$(dirname "$0")/.."
app=src-tauri/gen/android/app
[[ -f "$app/src/main/AndroidManifest.xml" ]] || {
  echo "请先运行 pnpm tauri android init --ci --skip-targets-install" >&2
  exit 1
}
debug="$app/src/debug"
manifest="$debug/AndroidManifest.xml"
paths="$debug/res/xml/file_paths.xml"
installer="$debug/java/UpdateInstaller.kt"
mkdir -p "$debug/res/xml" "$debug/java"
# Never overwrite a developer's custom files or race a concurrent build.
generated=()
cleanup() {
  for file in "${generated[@]}"; do rm -f -- "$file"; done
}
trap cleanup EXIT
for file in "$manifest" "$paths" "$installer"; do
  if ! (set -o noclobber; : > "$file"); then
    echo "调试工程已包含 $file，为避免覆盖已停止构建" >&2
    exit 1
  fi
  generated+=("$file")
done
cp src-tauri/android/UpdateInstaller.kt "$installer"
# Replace Tauri's broad default FileProvider paths with just the internal APK directory.
cat > "$paths" <<'XML'
<paths>
    <cache-path name="updates" path="updates/" />
</paths>
XML
cat > "$manifest" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
          xmlns:tools="http://schemas.android.com/tools">
    <uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" tools:node="remove" />
    <uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" tools:node="remove" />
    <uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />
    <application android:usesCleartextTraffic="false" tools:replace="android:usesCleartextTraffic" />
</manifest>
XML
pnpm tauri android build --ci --debug --apk --target aarch64 -- --locked

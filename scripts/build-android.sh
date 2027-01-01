#!/usr/bin/env bash
# Keep Tauri's LAN development server permissions out of the test APK.
set -euo pipefail
cd "$(dirname "$0")/.."
app=src-tauri/gen/android/app
[[ -f "$app/src/main/AndroidManifest.xml" ]] || {
  echo "请先运行 pnpm tauri android init --ci --skip-targets-install" >&2
  exit 1
}
manifest="$app/src/debug/AndroidManifest.xml"
mkdir -p "$(dirname "$manifest")"
# Do not replace a developer's custom manifest or race a concurrent build.
if ! (set -o noclobber; : > "$manifest"); then
  echo "调试清单已存在，为避免覆盖已停止构建" >&2
  exit 1
fi
trap 'rm -f -- "$manifest"' EXIT
cat > "$manifest" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
          xmlns:tools="http://schemas.android.com/tools">
    <uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" tools:node="remove" />
    <uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" tools:node="remove" />
    <application android:usesCleartextTraffic="false" tools:replace="android:usesCleartextTraffic" />
</manifest>
XML
pnpm tauri android build --ci --debug --apk --target aarch64 -- --locked

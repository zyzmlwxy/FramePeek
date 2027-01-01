#!/usr/bin/env bash
# Linux x64, JDK 21 and rustup. Install only the SDK packages used by FramePeek.
set -euo pipefail
source "$(dirname "$0")/env.sh" --android
: "${JAVA_HOME:?请先配置 JDK 21}"
"$JAVA_HOME/bin/javac" -version | grep -E '^javac 21([.]|$)'
ndk=${NDK_HOME##*/}
manager="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
if [[ ! -x "$manager" ]]; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL --retry 3 https://dl.google.com/android/repository/commandlinetools-linux-13114758_latest.zip -o "$tmp/tools.zip"
  echo "7ec965280a073311c339e571cd5de778b9975026cfcbe79f2b1cdcb1e15317ee  $tmp/tools.zip" | sha256sum -c -
  unzip -q "$tmp/tools.zip" -d "$tmp"
  mkdir -p "$ANDROID_HOME/cmdline-tools"
  mv -T "$tmp/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
fi

# Tauri's library compiles against API 36, its generated app against 37.
packages=(platform-tools 'platforms;android-36' 'platforms;android-37.0'
  'build-tools;36.0.0' 'build-tools;37.0.0' "ndk;$ndk")
if [[ ${CI:-} == true ]]; then
  # yes exits on SIGPIPE when sdkmanager closes stdin. Preserve sdkmanager's status.
  (set +o pipefail; yes | "$manager" --sdk_root="$ANDROID_HOME" --install "${packages[@]}")
else
  "$manager" --sdk_root="$ANDROID_HOME" --install "${packages[@]}"
fi
# Some SDK images use the major API number for an installed .0 platform.
api37=android-37.0
if [[ -s "$ANDROID_HOME/platforms/android-37/android.jar" ]]; then api37=android-37; fi
for file in platform-tools/adb platforms/android-36/android.jar "platforms/$api37/android.jar" \
  build-tools/{36,37}.0.0/apksigner "ndk/$ndk/source.properties" \
  "ndk/$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/clang"; do
  [[ -s "$ANDROID_HOME/$file" ]] || { echo "缺少 Android 组件：$file" >&2; exit 1; }
done
rustup target add aarch64-linux-android
if [[ -n ${GITHUB_ENV:-} ]]; then
  printf 'ANDROID_HOME=%s\nNDK_HOME=%s\n' "$ANDROID_HOME" "$NDK_HOME" >> "$GITHUB_ENV"
fi
printf 'export ANDROID_HOME=%q\nexport NDK_HOME=%q\n' "$ANDROID_HOME" "$NDK_HOME"

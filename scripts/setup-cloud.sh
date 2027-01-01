#!/usr/bin/env bash
# Bootstrap an x86-64 Linux development host from a clean checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
android=false
system=true
for arg in "$@"; do
  case "$arg" in
    --android) android=true ;;
    --skip-system) system=false ;;
    *) echo "用法：$0 [--android] [--skip-system]" >&2; exit 2 ;;
  esac
done
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo '此脚本适用于 Linux x64' >&2; exit 1; }

if $system; then
  admin=()
  if (( EUID != 0 )); then
    command -v sudo >/dev/null || { echo '缺少 sudo，请使用已装系统依赖的镜像和 --skip-system' >&2; exit 1; }
    admin=(sudo)
  fi
  "${admin[@]}" bash scripts/install-linux-deps.sh
fi

source scripts/env.sh --base
prefix="$HOME/.local/share/framepeek"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [[ $(node --version 2>/dev/null || true) != v24.* ]]; then
  curl -fsSL --retry 3 https://nodejs.org/dist/v24.22.3/node-v24.22.3-linux-x64.tar.xz -o "$tmp/node.tar.xz"
  echo "4f2b175a6d53a5c617a80dba2676238a0688cef28c6da4eba35c7d844e66fcfb  $tmp/node.tar.xz" | sha256sum -c -
  mkdir -p "$prefix"
  tar -xJf "$tmp/node.tar.xz" --strip-components=1 -C "$prefix"
fi
manager=$(node -p 'require("./package.json").packageManager')
if [[ "pnpm@$(pnpm --version 2>/dev/null || true)" != "$manager" ]]; then
  npm install --global --prefix "$prefix" "$manager"
fi
if ! command -v rustup >/dev/null; then
  curl -fsSL --retry 3 https://sh.rustup.rs -o "$tmp/rustup.sh"
  sh "$tmp/rustup.sh" -y --no-modify-path --profile minimal --default-toolchain none
fi
rustup toolchain install stable --profile minimal --component rustfmt,clippy
pnpm install --frozen-lockfile
if [[ -z ${CHROME_PATH:-} ]] && ! command -v google-chrome >/dev/null && ! command -v chromium >/dev/null; then
  pnpm exec playwright-core install --only-shell chromium
fi
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
node --version
pnpm --version
rustc --version
pnpm tauri --version
if $android; then
  source scripts/env.sh --android
  if ! "${JAVA_HOME:-}/bin/javac" -version 2>/dev/null | grep -Eq '^javac 21([.]|$)'; then
    curl -fsSL --retry 3 -o "$tmp/jdk.tar.gz" \
      'https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz'
    echo "bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e  $tmp/jdk.tar.gz" | sha256sum -c -
    mkdir -p "$prefix/jdk-21"
    tar -xzf "$tmp/jdk.tar.gz" --strip-components=1 -C "$prefix/jdk-21"
  fi
  bash scripts/setup-android.sh
  echo '进入开发环境请执行 source scripts/env.sh --android'
else
  echo '进入开发环境请执行 source scripts/env.sh'
fi

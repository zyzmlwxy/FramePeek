#!/usr/bin/env bash
# Ubuntu 24.04 / Debian 13. Run directly as root or with sudo.
set -euo pipefail
apt-get update
DEBIAN_FRONTEND=noninteractive apt-get install -y --no-remove \
  ca-certificates curl git build-essential pkg-config file xz-utils unzip \
  libwebkit2gtk-4.1-dev libssl-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev

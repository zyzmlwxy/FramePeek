#!/usr/bin/env bash
set -euo pipefail
apk=${1:?用法：scripts/verify-apk.sh 文件.apk}
tools="${ANDROID_HOME:?未配置 Android SDK}/build-tools/37.0.0"
"$tools/apksigner" verify --verbose --print-certs "$apk"
permissions=$("$tools/aapt2" dump permissions "$apk")
system_permissions=$(grep -F "uses-permission: name='android.permission." <<< "$permissions" | LC_ALL=C sort)
expected_permissions=$(printf "uses-permission: name='android.permission.%s'\n" INTERNET REQUEST_INSTALL_PACKAGES)
[[ "$system_permissions" == "$expected_permissions" ]] || {
  echo "预期 Android 系统权限仅含 INTERNET 和 REQUEST_INSTALL_PACKAGES" >&2
  exit 1
}
paths=$("$tools/aapt2" dump xmltree --file res/xml/file_paths.xml "$apk")
[[ $(grep -c 'E: .*path ' <<< "$paths") == 1 ]] &&
  grep -Fq 'E: cache-path ' <<< "$paths" &&
  grep -Fq 'A: path="updates/"' <<< "$paths" || {
  echo "FileProvider 必须仅开放内部缓存的 updates/ 子目录" >&2
  exit 1
}
unzip -p "$apk" 'classes*.dex' | LC_ALL=C grep -aF 'Lio/github/zyzmlwxy/framepeek/UpdateInstaller;' > /dev/null || {
  echo "安装包缺少 Android 更新桥接类" >&2
  exit 1
}
manifest=$("$tools/aapt2" dump xmltree --file AndroidManifest.xml "$apk")
grep -Eq 'android:usesCleartextTraffic\([^)]*\)=false$' <<< "$manifest" || {
  echo "APK 未禁用明文网络流量" >&2
  exit 1
}
# Check CRCs, required entries, ABI directories and actual ELF headers.
node --input-type=module - "$apk" <<'JS'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
const apk = process.argv[2]
const unzip = (...args) => execFileSync('unzip', [...args, apk], { encoding: 'utf8' })
unzip('-tq')
const entries = unzip('-Z1').trim().split('\n')
for (const file of ['AndroidManifest.xml', 'classes.dex', 'lib/arm64-v8a/libframepeek_lib.so']) {
  assert.equal(entries.filter(name => name === file).length, 1, file)
}
for (const name of entries.filter(path => path.startsWith('lib/') && path.endsWith('.so'))) {
  assert.match(name, /^lib\/arm64-v8a\/[^/]+\.so$/)
  const elf = execFileSync('unzip', ['-p', apk, name], { maxBuffer: 256 * 1024 ** 2 })
  assert.equal(elf.subarray(0, 6).toString('hex'), '7f454c460201', name)
  assert.equal(elf.readUInt16LE(18), 183, name)
  console.log(name, 'ELF64 AArch64')
}
JS
sha256sum "$apk"

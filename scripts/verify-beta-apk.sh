#!/usr/bin/env bash
# The reference must be a trusted build from the same distribution channel.
set -euo pipefail
if [[ $# != 2 ]]; then
  echo "用法：bash scripts/verify-beta-apk.sh 已信任的旧版.apk 待发布的新版.apk" >&2
  exit 1
fi
tools="${ANDROID_HOME:?未配置 Android SDK}/build-tools/37.0.0"
node --input-type=module - "$(dirname "$0")/.." "$tools" "$1" "$2" <<'JS'
import { spawnSync } from 'node:child_process'
import { readFileSync, statSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'

const [root, tools, previous, next] = process.argv.slice(2).map(path => resolve(path))
const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'))
const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))

function requireCheck(ok, message) {
  if (!ok) {
    console.error(message)
    process.exit(1)
  }
}

function run(program, ...args) {
  const result = spawnSync(program, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] })
  requireCheck(!result.error && result.status === 0, `${basename(program)} 校验失败，已停止。`)
  return result.stdout
}

function signers(output) {
  // Only leaf certificate digests count. Public keys and source stamps are different fields.
  const count = output.match(/^Number of signers: (\d+)$/m)?.[1]
  const matches = output.matchAll(/^(?:V[\d.]+ )?Signer(?: #\d+)?:? certificate SHA-256 digest: ([\da-f]{64})$/gim)
  const certs = new Set(Array.from(matches, m => m[1].toLowerCase()))
  requireCheck(certs.size > 0 && certs.size === Number(count), '无法确认完整的 APK 签名证书集合。')
  return certs
}

function inspect(apk) {
  const report = run(join(tools, 'aapt2'), 'dump', 'badging', apk)
  const fields = report.match(/^package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'/m)
  requireCheck(fields && fields[1] === config.identifier, 'APK 包名与项目不一致。')
  requireCheck(/^native-code: 'arm64-v8a'$/m.test(report), 'APK 必须仅包含 ARM64。')
  const name = fields[3]
  requireCheck(/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(name), 'APK 版本名格式错误。')
  return { name, parts: name.split('.').map(Number), code: Number(fields[2]) }
}

requireCheck(config.version === version, '项目版本与 Tauri 配置不一致。')
requireCheck(basename(next) === `FramePeek-v${version}-android-arm64-debug.apk`, '新版 APK 文件名与项目版本不符。')
requireCheck(statSync(next).size <= 128 * 1024 ** 2, '新版 APK 超过客户端更新上限 128 MiB。')
const trusted = signers(run(join(tools, 'apksigner'), 'verify', '--verbose', '--print-certs', previous))
const candidate = signers(run('bash', join(root, 'scripts/verify-apk.sh'), next))
requireCheck(trusted.size === candidate.size && [...trusted].every(cert => candidate.has(cert)),
  '新版与旧版签名证书不一致，无法覆盖安装。')

const from = inspect(previous)
const to = inspect(next)
const [major, minor, patch] = to.parts
const expectedCode = config.bundle?.android?.versionCode ?? major * 1_000_000 + minor * 1_000 + patch
requireCheck(to.name === version && to.code === expectedCode, '新版 APK 版本名或版本号与项目不符。')
const changed = to.parts.findIndex((part, i) => part !== from.parts[i])
requireCheck(changed >= 0 && to.parts[changed] > from.parts[changed] && to.code > from.code,
  '新版 APK 的版本名和版本号必须同时递增。')
console.log(`测试版 APK 校验通过，v${from.name} (${from.code}) → v${to.name} (${to.code})，同签名 ARM64。`)
JS

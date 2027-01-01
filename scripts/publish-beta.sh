#!/usr/bin/env bash
# Run manually from a clean checkout. The default is read-only.
set -euo pipefail
mode=${6:-check}
if [[ $# -ne 5 && $# -ne 6 ]] || [[ ! $1 =~ ^[0-9]+$ || ! $mode =~ ^(check|--stage|--finish|--publish)$ ]]; then
  echo '用法：bash scripts/publish-beta.sh 运行ID 可信旧版.apk 新版.apk Windows产物.zip 说明.md [--stage|--finish|--publish]' >&2
  exit 1
fi
run=$1 previous=$2 apk=$3 archive=$4 notes=$5
repo=zyzmlwxy/FramePeek
version=$(node -p 'require("./package.json").version')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && -s $notes ]]
tag="v$version-beta"
commit=$(git rev-parse HEAD)
[[ -z $(git status --porcelain) ]] || { echo '工作区有改动，请先检查。' >&2; exit 1; }
bash scripts/verify-beta-apk.sh "$previous" "$apk"

# Bind the executable to this exact commit and the successful project CI.
base="repos/$repo/actions/runs/$run"
gh api "$base" | jq -e --arg sha "$commit" '
  .head_sha == $sha and .path == ".github/workflows/ci.yml" and .conclusion == "success"
' > /dev/null || { echo '该运行未通过或与当前提交不符。' >&2; exit 1; }
artifact="FramePeek-v$version-windows-x64"
digest=$(gh api "$base/artifacts" | jq -er --arg name "$artifact" '
  [.artifacts[] | select(.name == $name and .expired == false)] | select(length == 1) | .[0].digest')
sha() { sha256sum < "$1" | cut -d' ' -f1; }
[[ $digest == "sha256:$(sha "$archive")" ]] || { echo 'Windows 产物校验失败。' >&2; exit 1; }
work=$(mktemp -d)
exe="$work/$artifact.exe"
trap 'rm -f -- "$exe"; rmdir -- "$work"' EXIT
[[ $(unzip -Z1 "$archive") == "$artifact.exe" ]]
unzip -p "$archive" "$artifact.exe" > "$exe"
[[ -s $exe && $(stat -c %s "$exe") -le 134217728 ]]
sha256sum "$apk" "$exe"
[[ $mode != check ]] || { echo '校验通过，未上传。'; exit 0; }

# Never overwrite a tag, edit an older release, or mark a beta as latest.
existing=$(git ls-remote --tags "https://github.com/$repo.git" "refs/tags/$tag")
[[ -z $existing ]] || { echo '该标签已存在，未上传。' >&2; exit 1; }
drafts() {
  gh api "repos/$repo/releases" | jq -ce --arg tag "$tag" '[.[] | select(.tag_name == $tag)]'
}
if [[ $mode != --finish ]]; then
  [[ $(drafts) == '[]' ]] || { echo '已存在同名草稿或预发布，请先检查。' >&2; exit 1; }
  files=()
  if [[ $mode == --publish ]]; then files=("$apk" "$exe"); fi
  gh release create "$tag" "${files[@]}" --repo "$repo" --target "$commit" \
    --draft --prerelease --latest=false --title "FramePeek $tag 测试版" --notes-file "$notes"
fi
release=$(drafts | jq -ce --arg sha "$commit" --rawfile notes "$notes" '
  select(length == 1) | .[0] | select(.draft and .prerelease and .target_commitish == $sha and .body == $notes)')
id=$(jq -er '.id' <<< "$release")
[[ $id =~ ^[0-9]+$ ]]
if [[ $mode == --stage ]]; then
  # The runner can attach files to this draft. Publishing requires --finish.
  jq -e '.assets | length == 0' <<< "$release" >/dev/null
  blob=$({ printf '{"encoding":"base64","content":"'; base64 -w0 < "$apk"; printf '"}'; } |
    gh api --method POST "repos/$repo/git/blobs" --input - --jq .sha)
  [[ $blob == "$(git hash-object "$apk")" ]]
  ref="beta-draft/$id/$run/$blob/$(sha "$apk")"
  git push "https://github.com/$repo.git" "$commit:refs/heads/$ref"
  echo "等待附件任务成功后使用 --finish。临时分支 $ref"
  exit 0
fi

verify_files() {
  local path=$1 file name
  for file in "$apk" "$exe"; do
    name=$(basename "$file")
    jq -e --arg name "$name" --arg digest "sha256:$(sha "$file")" --argjson size "$(stat -c %s "$file")" \
      --arg url "https://github.com/$repo/releases/download/$path/$name" '
      (.assets | length) == 2 and any(.assets[]; .name == $name and .state == "uploaded"
        and .digest == $digest and .size == $size and .browser_download_url == $url)
    ' <<< "$release" >/dev/null || { echo "附件校验失败 $name" >&2; exit 1; }
  done
}
# Before publication GitHub may use a temporary path shared by the draft and its assets.
draft_url=$(jq -er '.html_url' <<< "$release")
path=${draft_url#"https://github.com/$repo/releases/tag/"}
[[ $path == "$tag" || $path =~ ^untagged-[a-f0-9]+$ ]]
verify_files "$path"
release=$(gh api --method PATCH "repos/$repo/releases/$id" -F draft=false -F prerelease=true -f make_latest=false)
jq -e --arg tag "$tag" --arg sha "$commit" '
  .draft == false and .prerelease and .tag_name == $tag and .target_commitish == $sha
' <<< "$release" >/dev/null
verify_files "$tag"
jq -r '.html_url' <<< "$release"

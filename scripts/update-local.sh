#!/usr/bin/env bash
# 重建并覆盖安装本机的 Plinth；可选先同步上游。
#
# 用法：bash scripts/update-local.sh [--upstream]
#
#   （无参数）   只重建当前分支并安装，不碰上游代码。
#   --upstream   先 git fetch 并把 upstream/dev 合进当前分支，再重建安装。
#
# 工作区有未提交改动、或合并有冲突时停下，不会自动丢弃任何内容。
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "工作区有未提交的改动，先提交或暂存再更新。" >&2
    exit 1
fi

if [[ ${1:-} == "--upstream" ]]; then
    git fetch upstream
    echo "把 upstream/dev 合进当前分支…"
    if ! git merge --no-edit upstream/dev; then
        echo "合并有冲突：解决后 git add 冲突文件 && git commit，再执行本脚本。" >&2
        exit 1
    fi
fi

echo "构建 release…"
cargo build --release -p plinth

app=${PLINTH_APP:-/Applications/Plinth.app}
if [[ ! -d "$app" ]]; then
    echo "找不到 $app，用 PLINTH_APP 指定安装位置。" >&2
    exit 1
fi

osascript -e 'tell application "Plinth" to quit' >/dev/null 2>&1 || true
sleep 2
cp target/release/plinth "$app/Contents/MacOS/plinth"
codesign --force --deep --sign - "$app" >/dev/null
open -a "$app"
echo "已更新并重启 $app"

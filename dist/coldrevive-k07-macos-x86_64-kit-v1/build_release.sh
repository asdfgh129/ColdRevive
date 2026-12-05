#!/bin/bash
# ColdRevive K-07 macOS x86_64 (Intel) 正式发布包构建脚本 v1
# 源码冻结: git commit 14282235858d98e581a29951086004ee6776b5f5 (v2.4.191)
# 判据: DOC-43 v1.0 K-07, sha256 25630fb3...1df50 (未改)
# 只产出体积/逐文件 sha256 观测，不写 pass，不改六个门禁机器字段。
# 与 Windows/Linux 两包同版本同 commit；macOS arm 不在本次发布组合，不产包。
set -o pipefail
cd "$(dirname "$0")" || exit 1

PY=python3
ROOT="$(pwd)"
SOURCE="$ROOT/source"
STAGE="$ROOT/stage"
OUT="$ROOT/out"
VERSION="2.4.191"
COMMIT="14282235858d98e581a29951086004ee6776b5f5"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "ERROR: this kit is for macOS x86_64 only; got $(uname -s)" >&2
  exit 2
fi
if [ "$(uname -m)" != "x86_64" ]; then
  echo "ERROR: this kit targets x86_64 (Intel); got $(uname -m). arm64 is out of scope." >&2
  exit 2
fi
check_tool() {
  if ! command -v "$1" >/dev/null 2>&1; then
    printf 'ERROR: required tool not found: [%s]\n' "$1" >&2
    exit 2
  fi
}
check_tool "$PY"
check_tool cargo
check_tool rustc

if ! xcode-select -p >/dev/null 2>&1; then
  echo "WARN: xcode-select not configured; run: xcode-select --install" >&2
fi

echo "ColdRevive K-07 macOS x86_64 release build"
echo "  commit: $COMMIT"
echo "  version: $VERSION"
echo "  rustc: $(rustc --version 2>&1)"
echo "  python: $($PY --version 2>&1)"

cd "$SOURCE" || exit 1
# 首次构建需联网拉 crates.io；之后同机可重复。CARGO_INCREMENTAL=0 与既有证据一致。
echo "[1/3] cargo build --release --workspace"
CARGO_INCREMENTAL=0 cargo build --release --workspace || {
  echo "ERROR: cargo build failed; see cargo output above" >&2
  exit 3
}

for b in coldrevived coldrevive-cli coldrevive-ed2k; do
  if [ ! -f "target/release/$b" ]; then
    echo "ERROR: missing release binary: target/release/$b" >&2
    exit 3
  fi
done

echo "[2/3] stage release files"
rm -rf "$STAGE" "$OUT"
mkdir -p "$STAGE" "$OUT"
cp target/release/coldrevived "$STAGE/coldrevived"
cp target/release/coldrevive-cli "$STAGE/coldrevive-cli"
cp target/release/coldrevive-ed2k "$STAGE/coldrevive-ed2k"
cp config/coldrevive.example.toml "$STAGE/coldrevive.example.toml"
cp README.md "$STAGE/README.md"

echo "[3/3] package with K-07 tool (same as Windows/Linux)"
"$PY" "$ROOT/package_release.py" \
  --stage-dir "$STAGE" \
  --out "$OUT" \
  --version "$VERSION" \
  --platform macos \
  --arch x86_64 \
  --git-commit "$COMMIT" \
  --format targz

echo "DONE. Deliver these two files back to the project:"
echo "  $OUT/coldrevive-$VERSION-macos-x86_64.tar.gz"
echo "  $OUT/coldrevive-$VERSION-macos-x86_64.manifest.json"
echo "This script does not assign pass and does not modify gate fields."

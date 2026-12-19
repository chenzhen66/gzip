#!/usr/bin/env bash
# 构建 轻zip（qzip，当前仅 Apple Silicon / arm64）并生成可直接运行的 .app 与 zip 分发包。
# 后续适配多架构（Universal 2）与 Windows 时，可在此扩展 --target 参数。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

if [ "$(uname -m)" != "arm64" ]; then
  echo "错误：当前发布仅包含 Apple Silicon（arm64）。请在 M 系列芯片的 Mac 上构建（当前：$(uname -m)）。" >&2
  exit 1
fi

echo "==> 构建前端"
npm run build

echo "==> 构建 Tauri 应用（release / arm64）"
npx tauri build

SRC_APP="$ROOT/src-tauri/target/release/bundle/macos/qzip.app"
if [ ! -d "$SRC_APP" ]; then
  # Tauri 可能按 productName 使用不同大小写，做一次兜底查找
  SRC_APP="$(find "$ROOT/src-tauri/target/release/bundle/macos" -maxdepth 1 -name '*.app' | head -n 1)"
fi
if [ -z "${SRC_APP:-}" ] || [ ! -d "$SRC_APP" ]; then
  echo "错误：未找到构建产物（bundle/macos/*.app）" >&2
  exit 1
fi

mkdir -p "$ROOT/release"
rm -rf "$ROOT/release/qzip.app" "$ROOT/release/QingZip.app"
cp -R "$SRC_APP" "$ROOT/release/qzip.app"

echo "==> 编译访达右键扩展（Finder Sync）"
EXT_DIR="$ROOT/release/qzip.app/Contents/PlugIns/QZipFinderSync.appex"
rm -rf "$EXT_DIR"
mkdir -p "$EXT_DIR/Contents/MacOS" "$EXT_DIR/Contents/Resources"
cp "$ROOT/finder-extension/Info.plist" "$EXT_DIR/Contents/Info.plist"
cp "$ROOT/assets/icon.png" "$EXT_DIR/Contents/Resources/icon.png"
swiftc -O -target arm64-apple-macos11.0 -module-name QZipFinderSync -application-extension \
  "$ROOT/finder-extension/FinderSync.swift" -o "$EXT_DIR/Contents/MacOS/qzipFinderSync" \
  -framework FinderSync -framework Cocoa -Xlinker -e -Xlinker _NSExtensionMain
codesign --force --sign - --identifier com.phanthy.qzip.FinderSync --entitlements "$ROOT/finder-extension/QZipFinderSync.entitlements" "$EXT_DIR" >/dev/null

PLIST="$ROOT/release/qzip.app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName 轻zip" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleName qzip" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :LSMinimumSystemVersion 11.0" "$PLIST"

echo "==> Ad-hoc 签名并校验"
codesign --force --sign - "$ROOT/release/qzip.app" >/dev/null
codesign --verify --deep --strict "$ROOT/release/qzip.app"

echo "==> 注册到 LaunchServices（访达「打开方式」可见）"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [ -x "$LSREGISTER" ]; then
  "$LSREGISTER" -f "$ROOT/release/qzip.app" || true
fi
echo "==> 注册并启用访达右键扩展"
if [ -x /usr/bin/pluginkit ]; then
  /usr/bin/pluginkit -a "$EXT_DIR" >/dev/null 2>&1 || true
  /usr/bin/pluginkit -e use -i com.phanthy.qzip.FinderSync >/dev/null 2>&1 || true
fi

echo "==> 生成 zip 分发包"
rm -f "$ROOT/release/qzip-1.0.0-arm64.zip" "$ROOT/release/QingZip-1.0.0-arm64.zip" "$ROOT/release/QingZip-1.0.0-universal.zip"
ditto -c -k --keepParent "$ROOT/release/qzip.app" "$ROOT/release/qzip-1.0.0-arm64.zip"

echo "完成："
echo "  $ROOT/release/qzip.app"
echo "  $ROOT/release/qzip-1.0.0-arm64.zip"
lipo -info "$ROOT/release/qzip.app/Contents/MacOS/qzip"

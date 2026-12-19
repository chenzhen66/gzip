#!/usr/bin/env bash
# 构建 GPUI 版 轻zip（qzip-gpui.app）
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT/gpui-app"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
echo "==> cargo build --release（GPUI / Metal）"
cargo build --release
APP="$ROOT/gpui-app/release/qzip-gpui.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/gpui-app/target/release/qzip-gpui" "$APP/Contents/MacOS/qzip-gpui"
cp "$ROOT/src-tauri/icons/icon.icns" "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleDisplayName</key><string>轻zip</string>
  <key>CFBundleExecutable</key><string>qzip-gpui</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundleIdentifier</key><string>com.phanthy.qzip.gpui</string>
  <key>CFBundleName</key><string>qzip-gpui</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>ZIP 压缩包</string>
      <key>CFBundleTypeExtensions</key><array><string>zip</string><string>zipx</string><string>jar</string><string>001</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>public.zip-archive</string></array>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>7-Zip 压缩包</string>
      <key>CFBundleTypeExtensions</key><array><string>7z</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>org.7-zip.7-zip-archive</string></array>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>RAR 压缩包</string>
      <key>CFBundleTypeExtensions</key><array><string>rar</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>com.rarlab.rar-archive</string></array>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>TAR 归档</string>
      <key>CFBundleTypeExtensions</key><array><string>tar</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>public.tar-archive</string></array>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Gzip 压缩文件</string>
      <key>CFBundleTypeExtensions</key><array><string>gz</string><string>tgz</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>org.gnu.gnu-zip-archive</string></array>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Bzip2 压缩文件</string>
      <key>CFBundleTypeExtensions</key><array><string>bz2</string><string>tbz2</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>XZ 压缩文件</string>
      <key>CFBundleTypeExtensions</key><array><string>xz</string><string>txz</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Zstandard 压缩文件</string>
      <key>CFBundleTypeExtensions</key><array><string>zst</string><string>tzst</string><string>zstd</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Default</string>
    </dict>
  </array>
</dict></plist>
PLIST

echo "==> 编译访达右键扩展（Finder Sync）"
EXT_DIR="$APP/Contents/PlugIns/QZipFinderSync.appex"
mkdir -p "$EXT_DIR/Contents/MacOS" "$EXT_DIR/Contents/Resources"
cp "$ROOT/finder-extension/Info.plist" "$EXT_DIR/Contents/Info.plist"
cp "$ROOT/assets/icon.png" "$EXT_DIR/Contents/Resources/icon.png"
swiftc -O -target arm64-apple-macos13.0 -module-name QZipFinderSync -application-extension \
  "$ROOT/finder-extension/FinderSync.swift" -o "$EXT_DIR/Contents/MacOS/qzipFinderSync" \
  -framework FinderSync -framework Cocoa -Xlinker -e -Xlinker _NSExtensionMain
codesign --force --sign - --identifier com.phanthy.qzip.FinderSync --entitlements "$ROOT/finder-extension/QZipFinderSync.entitlements" "$EXT_DIR" >/dev/null

codesign --force --sign - "$APP" >/dev/null 2>&1
codesign --verify --deep --strict "$APP"
echo "完成：$APP"

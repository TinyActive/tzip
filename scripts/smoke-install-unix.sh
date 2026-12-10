#!/usr/bin/env bash
# Kiểm tra sau khi build bộ cài: cài thật, đăng ký lệnh tzip, rồi gõ `tzip` trong một shell đăng nhập mới.
# Dùng: smoke-install-unix.sh <macos|appimage>   (chạy ở thư mục gốc repo, sau `tauri build`)
set -euo pipefail

mode="${1:?cần macos hoặc appimage}"
cd "$(git rev-parse --show-toplevel)"

# Dùng HOME riêng để không đụng cấu hình của máy chạy.
export HOME="$(mktemp -d)"
unset XDG_DATA_HOME XDG_CONFIG_HOME APPIMAGE

check_new_shell() {
  local shell="$1"
  "$shell" -lc 'command -v tzip && tzip --version && tzip formats | head -n 3'
  [[ "$("$shell" -lc 'tzip --version')" == tzip* ]]
}

case "$mode" in
  macos)
    dmg="$(compgen -G 'target/universal-apple-darwin/release/bundle/dmg/*.dmg' | head -n1)"
    mnt="$(mktemp -d)"
    hdiutil attach "$dmg" -mountpoint "$mnt" -nobrowse -quiet
    app="$HOME/Applications"
    mkdir -p "$app"
    cp -R "$mnt/TZip.app" "$app/"
    hdiutil detach "$mnt" -quiet
    bin="$app/TZip.app/Contents/MacOS"
    test -x "$bin/tzip"
    lipo -archs "$bin/tzip"
    "$bin/tzip" --version
    "$bin/tzip-desktop" --cli-register
    check_new_shell zsh
    test -L "$HOME/.local/bin/tzip"
    again="$("$bin/tzip-desktop" --cli-register)"
    grep -qi 'already' <<<"$again" || { echo "đăng ký lần hai phải là no-op: $again" >&2; exit 1; }
    "$bin/tzip" path uninstall
    if zsh -lc 'command -v tzip' >/dev/null 2>&1; then echo "tzip còn trên PATH sau khi gỡ" >&2; exit 1; fi
    ;;
  appimage)
    img="$(compgen -G 'target/release/bundle/appimage/*.AppImage' | head -n1)"
    chmod +x "$img"
    cp "$img" "$HOME/TZip.AppImage"
    APPIMAGE_EXTRACT_AND_RUN=1 "$HOME/TZip.AppImage" --cli-register
    rm -f "$HOME/TZip.AppImage"
    test -x "$HOME/.local/share/tzip/bin/tzip"
    test -L "$HOME/.local/bin/tzip"
    check_new_shell bash
    "$HOME/.local/bin/tzip" path uninstall
    test ! -e "$HOME/.local/bin/tzip"
    ;;
  *) echo "chế độ không hợp lệ: $mode" >&2; exit 1 ;;
esac

echo "OK: $mode"

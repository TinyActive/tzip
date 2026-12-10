#!/usr/bin/env bash
# Gom và đặt tên thống nhất các gói đã build vào <outdir> (dùng trong CI sau `tauri build`).
# Dùng: collect-artifacts.sh <linux|windows|macos> <version> <outdir>
set -euo pipefail

os="${1:?cần hệ điều hành: linux|windows|macos}"
ver="${2:?cần version}"
out="${3:?cần thư mục đầu ra}"
cd "$(git rev-parse --show-toplevel)"
mkdir -p "$out"

one() {
  local f
  f="$(compgen -G "$1" | head -n1 || true)"
  [[ -n "$f" ]] || { echo "Không tìm thấy tệp theo mẫu: $1" >&2; exit 1; }
  printf '%s' "$f"
}

case "$os" in
  linux)
    b=target/release/bundle
    machine="$(uname -m)"
    bash scripts/rename-linux-packages.sh "$b"
    deb="$(one "$b/deb/*.deb")"
    pkg="$(dpkg-deb -f "$deb" Package)"
    arch="$(dpkg-deb -f "$deb" Architecture)"
    [[ "$pkg" == tzip ]] || { echo "Tên gói deb là '$pkg', mong đợi 'tzip'" >&2; exit 1; }
    listing="$(dpkg-deb -c "$deb")"
    grep -qE ' \./usr/bin/tzip$' <<<"$listing" || { echo "Gói deb thiếu /usr/bin/tzip" >&2; exit 1; }
    cp "$deb" "$out/tzip_${ver}_${arch}.deb"

    rpm="$(one "$b/rpm/*.rpm")"
    if command -v rpm >/dev/null; then
      name="$(rpm -qp --qf '%{NAME}' "$rpm")"
      [[ "$name" == tzip ]] || { echo "Tên gói rpm là '$name', mong đợi 'tzip'" >&2; exit 1; }
      listing="$(rpm -qpl "$rpm")"
      grep -qx '/usr/bin/tzip' <<<"$listing" || { echo "Gói rpm thiếu /usr/bin/tzip" >&2; exit 1; }
      cp "$rpm" "$out/tzip-${ver}-$(rpm -qp --qf '%{RELEASE}.%{ARCH}' "$rpm").rpm"
    else
      cp "$rpm" "$out/"
    fi

    if [[ "$machine" == x86_64 ]]; then
      cp "$(one "$b/appimage/*.AppImage")" "$out/TZip_${ver}_amd64.AppImage"
    fi
    tar -C target/release -czf "$out/tzip-${ver}-linux-${machine}.tar.gz" tzip
    ;;
  windows)
    b=target/release/bundle
    cp "$(one "$b/nsis/*-setup.exe")" "$out/"
    cp "$(one "$b/msi/*.msi")" "$out/"
    tmp="$(mktemp -d)"
    cp target/release/tzip.exe target/release/tzip-desktop.exe LICENSE "$tmp/"
    (cd "$tmp" && 7z a -tzip "$OLDPWD/$out/TZip_${ver}_windows-x64-portable.zip" tzip.exe tzip-desktop.exe LICENSE >/dev/null)
    ;;
  macos)
    b=target/universal-apple-darwin/release/bundle
    cp "$(one "$b/dmg/*.dmg")" "$out/"
    tar -C target/release -czf "$out/tzip-${ver}-macos-universal.tar.gz" tzip
    ;;
  *) echo "hệ điều hành không hợp lệ: $os" >&2; exit 1 ;;
esac

ls -l "$out"

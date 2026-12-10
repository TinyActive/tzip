#!/usr/bin/env bash
# Tauri đặt tên gói Linux theo kebab-case của productName ("TZip" -> "t-zip").
# Script này đóng gói lại .deb/.rpm do Tauri tạo thành gói tên "tzip" (nội dung giữ nguyên).
# Dùng: rename-linux-packages.sh <bundle_dir>   (ví dụ target/release/bundle)
# Cần: dpkg-deb; rpm, rpmbuild, cpio (gói `rpm`, `cpio`).
set -euo pipefail

bundle="$(cd "${1:?cần thư mục bundle}" && pwd)"
want=tzip

for deb in "$bundle"/deb/*.deb; do
  [[ -e "$deb" ]] || continue
  cur="$(dpkg-deb -f "$deb" Package)"
  if [[ "$cur" == "$want" ]]; then continue; fi
  ver="$(dpkg-deb -f "$deb" Version)"
  arch="$(dpkg-deb -f "$deb" Architecture)"
  tmp="$(mktemp -d)"
  dpkg-deb -R "$deb" "$tmp/pkg"
  sed -i "s/^Package: .*/Package: $want/" "$tmp/pkg/DEBIAN/control"
  if [[ -d "$tmp/pkg/usr/share/doc/$cur" ]]; then mv "$tmp/pkg/usr/share/doc/$cur" "$tmp/pkg/usr/share/doc/$want"; fi
  rm -f "$deb"
  dpkg-deb --root-owner-group -Zxz -b "$tmp/pkg" "$bundle/deb/${want}_${ver}_${arch}.deb" >/dev/null
  rm -rf "$tmp"
  echo "deb: $cur -> $want ($ver, $arch)"
done

for rpm in "$bundle"/rpm/*.rpm; do
  [[ -e "$rpm" ]] || continue
  cur="$(rpm -qp --qf '%{NAME}' "$rpm")"
  if [[ "$cur" == "$want" ]]; then continue; fi
  ver="$(rpm -qp --qf '%{VERSION}' "$rpm")"
  rel="$(rpm -qp --qf '%{RELEASE}' "$rpm")"
  arch="$(rpm -qp --qf '%{ARCH}' "$rpm")"
  summary="$(rpm -qp --qf '%{SUMMARY}' "$rpm")"
  license="$(rpm -qp --qf '%{LICENSE}' "$rpm")"
  desc="$(rpm -qp --qf '%{DESCRIPTION}' "$rpm")"
  tmp="$(mktemp -d)"
  mkdir -p "$tmp/root" "$tmp/top"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
  # rpm2cpio của gói do Tauri tạo có thể báo "unexpected end of file" (thiếu phần đuôi gzip) dù dữ liệu đầy đủ,
  # nên bỏ qua mã thoát của nó và kiểm tra từng tệp sau khi giải nén.
  rpm2cpio "$rpm" > "$tmp/payload.cpio" || echo "cảnh báo: rpm2cpio báo lỗi, kiểm tra nội dung sau khi giải nén" >&2
  (cd "$tmp/root" && cpio -idm --quiet < "$tmp/payload.cpio")
  while IFS= read -r p; do
    [[ -e "$tmp/root$p" || -L "$tmp/root$p" ]] || { echo "thiếu $p sau khi giải nén gói rpm" >&2; exit 1; }
  done < <(rpm -qpl "$rpm")
  {
    echo "Name: $want"
    echo "Version: $ver"
    echo "Release: $rel"
    echo "Summary: ${summary:-TZip}" | sed 's/%/%%/g'
    echo "License: ${license:-MIT}"
    echo "AutoReqProv: no"
    rpm -qp --requires "$rpm" | grep -v '^rpmlib(' | grep -v '^/bin/sh$' | sed 's/^/Requires: /' || true
    echo
    echo "%description"
    echo "${desc:-TZip archive manager}" | sed 's/%/%%/g'
    echo
    echo "%install"
    echo "cp -a $tmp/root/. %{buildroot}/"
    echo
    echo "%files"
    echo "%defattr(-,root,root,-)"
    while IFS= read -r p; do
      if [[ -d "$tmp/root$p" && ! -L "$tmp/root$p" ]]; then echo "%dir \"$p\""; else echo "\"$p\""; fi
    done < <(rpm -qpl "$rpm")
  } > "$tmp/top/SPECS/$want.spec"
  rm -f "$rpm"
  rpmbuild -bb --quiet --target "$arch" \
    --define "_topdir $tmp/top" \
    --define "_build_id_links none" \
    --define "debug_package %{nil}" \
    --define "__os_install_post %{nil}" \
    --define "_binary_payload w9.gzdio" \
    "$tmp/top/SPECS/$want.spec"
  mv "$tmp/top/RPMS/$arch/"*.rpm "$bundle/rpm/"
  rm -rf "$tmp"
  echo "rpm: $cur -> $want ($ver-$rel, $arch)"
done

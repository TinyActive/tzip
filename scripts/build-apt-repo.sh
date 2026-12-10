#!/usr/bin/env bash
# Dựng/cập nhật APT repo trong <site>/apt từ các tệp .deb mới, rồi ký Release.
# Dùng: build-apt-repo.sh <site_dir> <debs_dir>
# Môi trường: GPG_KEY_ID (bắt buộc), GPG_PASSPHRASE (tùy chọn), KEEP_VERSIONS (mặc định 5).
set -euo pipefail

site="${1:?cần thư mục site}"
debs="${2:?cần thư mục chứa .deb}"
keep="${KEEP_VERSIONS:-5}"
key="${GPG_KEY_ID:?cần GPG_KEY_ID}"
archs=(amd64 arm64)

apt_dir="$site/apt"
pool="$apt_dir/pool/main/t/tzip"
mkdir -p "$pool"
cp -f "$debs"/*.deb "$pool"/

for arch in "${archs[@]}"; do
  mapfile -t files < <(ls "$pool"/tzip_*_"$arch".deb 2>/dev/null | sort -V)
  if ((${#files[@]} > keep)); then
    for f in "${files[@]::${#files[@]}-keep}"; do rm -f "$f"; done
  fi
done

cd "$apt_dir"
rm -rf dists
for arch in "${archs[@]}"; do
  d="dists/stable/main/binary-$arch"
  mkdir -p "$d"
  apt-ftparchive --arch "$arch" packages pool > "$d/Packages"
  gzip -9nkf "$d/Packages"
done

apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=TZip \
  -o APT::FTPArchive::Release::Label=TZip \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Architectures="${archs[*]}" \
  -o APT::FTPArchive::Release::Components=main \
  -o APT::FTPArchive::Release::Description="TZip APT repository" \
  release dists/stable > dists/stable/Release.tmp
mv dists/stable/Release.tmp dists/stable/Release

pp=()
if [[ -n "${GPG_PASSPHRASE:-}" ]]; then pp=(--pinentry-mode loopback --passphrase "$GPG_PASSPHRASE"); fi
gpg --batch --yes "${pp[@]}" --local-user "$key" --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes "${pp[@]}" --local-user "$key" --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release

echo "APT repo: $(ls pool/main/t/tzip | wc -l) gói"

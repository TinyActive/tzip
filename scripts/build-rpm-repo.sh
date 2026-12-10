#!/usr/bin/env bash
# Dựng/cập nhật RPM repo trong <site>/rpm từ các tệp .rpm mới; ký từng gói và repomd.xml.
# Dùng: build-rpm-repo.sh <site_dir> <rpms_dir>
# Môi trường: GPG_KEY_ID (bắt buộc), GPG_PASSPHRASE (tùy chọn), KEEP_VERSIONS (mặc định 5).
set -euo pipefail

site="${1:?cần thư mục site}"
rpms="${2:?cần thư mục chứa .rpm}"
keep="${KEEP_VERSIONS:-5}"
key="${GPG_KEY_ID:?cần GPG_KEY_ID}"
archs=(x86_64 aarch64)

pp=()
if [[ -n "${GPG_PASSPHRASE:-}" ]]; then
  passfile="$(mktemp)"
  trap 'rm -f "$passfile"' EXIT
  chmod 600 "$passfile"
  printf '%s' "$GPG_PASSPHRASE" > "$passfile"
  pp=(--pinentry-mode loopback --passphrase-file "$passfile")
fi

if [[ -z "${CI:-}" ]]; then
  echo "Script này ghi ~/.rpmmacros nên chỉ chạy trong CI (đặt CI=true nếu thật sự muốn chạy cục bộ)." >&2
  exit 1
fi
cat > "$HOME/.rpmmacros" <<EOF
%_gpg_name $key
%_gpg_digest_algo sha256
%_gpg_sign_cmd_extra_args ${pp[*]:-}
EOF

for arch in "${archs[@]}"; do
  dir="$site/rpm/$arch"
  mkdir -p "$dir"
  new=("$rpms"/*."$arch".rpm)
  if [[ -e "${new[0]}" ]]; then
    for f in "${new[@]}"; do
      cp -f "$f" "$dir/"
      rpmsign --addsign "$dir/$(basename "$f")"
    done
  fi
  mapfile -t files < <(ls "$dir"/tzip-*."$arch".rpm 2>/dev/null | sort -V)
  if ((${#files[@]} > keep)); then
    for f in "${files[@]::${#files[@]}-keep}"; do rm -f "$f"; done
  fi
  if ((${#files[@]} > 0)); then
    createrepo_c --update --general-compress-type gz "$dir"
    gpg --batch --yes "${pp[@]}" --local-user "$key" --armor --detach-sign -o "$dir/repodata/repomd.xml.asc" "$dir/repodata/repomd.xml"
  fi
done

echo "RPM repo cập nhật xong"

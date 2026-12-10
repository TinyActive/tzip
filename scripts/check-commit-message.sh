#!/usr/bin/env bash
# Kiểm tra thông điệp commit / tiêu đề PR theo Conventional Commits.
# Dùng: check-commit-message.sh "<thông điệp>"   hoặc   check-commit-message.sh <tệp>   (hook commit-msg)
# Mã thoát: 0 hợp lệ, 1 không hợp lệ.
set -euo pipefail

arg="${1:-}"
if [[ -n "$arg" && -f "$arg" ]]; then
  first_line="$(grep -v '^#' "$arg" | sed -n '1p')"
else
  first_line="$(printf '%s\n' "$arg" | sed -n '1p')"
fi

pattern='^(feat|fix|perf|refactor|docs|style|test|build|ci|chore|revert)(\([a-z0-9._/-]+\))?!?: [^ ].{0,99}$'

if [[ "$first_line" =~ ^Merge\  ]] || [[ "$first_line" =~ ^Revert\ \" ]] || [[ "$first_line" =~ ^(fixup|squash|amend)! ]]; then
  exit 0
fi

if [[ "$first_line" =~ $pattern ]]; then
  exit 0
fi

cat >&2 <<EOF
Thông điệp commit/tiêu đề PR không đúng chuẩn Conventional Commits:
  "$first_line"

Dạng đúng:  <type>(<scope>)?: <mô tả ngắn>
  type : feat | fix | perf | refactor | docs | style | test | build | ci | chore | revert
  scope: tùy chọn, chữ thường (core, cli, desktop, ui, shell, ci, docs ...)
  Thay đổi phá vỡ tương thích: thêm "!" (feat(core)!: ...) hoặc footer "BREAKING CHANGE: ..."
Ví dụ:
  feat(ui): thêm hộp thoại chọn định dạng
  fix(core): sửa lỗi đọc ZIP64
  docs: cập nhật hướng dẫn cài đặt

Ảnh hưởng tới version: feat -> minor, mọi loại khác -> patch, "!" hoặc BREAKING CHANGE -> major (minor khi còn 0.x).
Xem CONTRIBUTING.md.
EOF
exit 1

#!/usr/bin/env bash
# Ghi đè version workspace trong Cargo.toml (chỉ trong bản làm việc của CI, không commit).
# Tauri lấy version từ Cargo.toml của crate archive-desktop (tauri.conf.json không khai báo version).
set -euo pipefail

ver="${1:?cần version dạng X.Y.Z}"
[[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version không hợp lệ: $ver" >&2; exit 1; }

cd "$(git rev-parse --show-toplevel)"
awk -v v="$ver" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' Cargo.toml > Cargo.toml.new
mv Cargo.toml.new Cargo.toml
grep -m1 '^version = ' Cargo.toml

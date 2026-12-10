#!/usr/bin/env bash
# Bật hook Git của dự án (kiểm tra thông điệp commit theo Conventional Commits).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
git config core.hooksPath .githooks
echo "Đã bật hook: core.hooksPath = .githooks"

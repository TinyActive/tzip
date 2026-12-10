#!/usr/bin/env bash
# Tính version phát hành kế tiếp từ git tag (vX.Y.Z) và các commit kể từ tag gần nhất.
#
# Quy tắc (Conventional Commits, lấy mức cao nhất trong các commit mới):
#   type!: / "BREAKING CHANGE:"  -> major (khi đang 0.x chỉ tăng minor)
#   feat                         -> minor
#   fix, perf, refactor, ...     -> patch
#   không đúng chuẩn             -> patch (dự phòng, kèm cảnh báo)
# Ghi đè: INPUT_BUMP=patch|minor|major, INPUT_VERSION=X.Y.Z, footer "Release-As: X.Y.Z".
# Chống trùng: bỏ qua nếu HEAD đã có tag; nếu tag đích đã tồn tại thì tăng patch tới khi chưa có.
#
# Đầu ra (GITHUB_OUTPUT hoặc stdout): release, version, tag, prev_tag, bump, reason.
# Môi trường tùy chọn: MAIN_TIP (nếu khác HEAD thì coi là commit đã cũ và bỏ qua).
set -euo pipefail

BUMP="${INPUT_BUMP:-auto}"
FORCE_VERSION="${INPUT_VERSION:-}"
FORCE_VERSION="${FORCE_VERSION#v}"
OUT="${GITHUB_OUTPUT:-/dev/stdout}"
SUMMARY="${GITHUB_STEP_SUMMARY:-/dev/null}"
IGNORE_RE='^(.*\.md|docs/|\.github/|\.githooks/|scripts/|LICENSE$|\.gitignore$|\.gitattributes$)'
SEMVER_RE='^[0-9]+\.[0-9]+\.[0-9]+$'

emit() { echo "$1=$2" >> "$OUT"; }
warn() { echo "::warning::$1" >&2; }
semver_gt() { [[ "$1" != "$2" && "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" == "$1" ]]; }

skip() {
  emit release false
  emit version ""
  emit tag ""
  emit prev_tag "$last_tag"
  emit bump ""
  emit reason "$1"
  echo "Bỏ qua phát hành: $1" >&2
  printf '### Phát hành: bỏ qua\n\n%s\n' "$1" >> "$SUMMARY"
  exit 0
}

last_tag="$(git describe --tags --match 'v[0-9]*.[0-9]*.[0-9]*' --abbrev=0 2>/dev/null || true)"
head_sha="$(git rev-parse HEAD)"

if [[ -n "${MAIN_TIP:-}" && "$MAIN_TIP" != "$head_sha" ]]; then
  skip "commit $head_sha không còn là đầu nhánh main ($MAIN_TIP); lần chạy cho commit mới hơn sẽ phát hành."
fi

explicit=0
if [[ "$BUMP" != auto || -n "$FORCE_VERSION" ]]; then explicit=1; fi

if [[ $explicit -eq 0 ]]; then
  at_head="$(git tag --points-at HEAD -l 'v[0-9]*.[0-9]*.[0-9]*' | head -n1)"
  if [[ -n "$at_head" ]]; then skip "commit này đã được phát hành là $at_head."; fi
fi

range="HEAD"
[[ -n "$last_tag" ]] && range="$last_tag..HEAD"

if [[ $explicit -eq 0 && -n "$last_tag" ]]; then
  changed="$(git diff --name-only "$last_tag" HEAD | grep -Ev "$IGNORE_RE" || true)"
  [[ -z "$changed" ]] && skip "kể từ $last_tag chỉ thay đổi tài liệu/CI/scripts, không ảnh hưởng sản phẩm."
fi

conv_re='^([a-z]+)(\([^)]*\))?(!)?: .+'
level=0
release_as=""
nonconforming=()
rows=""
total=0
skipped=0

for sha in $(git rev-list --reverse $range); do
  total=$((total + 1))
  subj="$(git log -1 --format=%s "$sha")"
  body="$(git log -1 --format=%b "$sha")"
  c_level=0
  ok=1
  if [[ "$subj" =~ $conv_re ]]; then
    type="${BASH_REMATCH[1]}"
    bang="${BASH_REMATCH[3]}"
    case "$type" in
      feat) c_level=1 ;;
      fix | perf | refactor | docs | style | test | build | ci | chore | revert) c_level=0 ;;
      *) ok=0 ;;
    esac
    [[ -n "$bang" ]] && c_level=2
  elif [[ "$subj" =~ ^Merge\  || "$subj" =~ ^Revert\ \" ]]; then
    c_level=0
  else
    ok=0
  fi
  if grep -qE '^BREAKING[ -]CHANGE:' <<<"$body"; then c_level=2; fi
  if grep -qF '[skip release]' <<<"$subj$body"; then skipped=$((skipped + 1)); fi
  ra="$(grep -oiE '^Release-As: *v?[0-9]+\.[0-9]+\.[0-9]+' <<<"$body" | tail -n1 | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' || true)"
  [[ -n "$ra" ]] && release_as="$ra"
  if [[ $c_level -gt $level ]]; then level=$c_level; fi
  mark="ok"
  if [[ $ok -eq 0 ]]; then
    mark="KHÔNG ĐÚNG CHUẨN (tính là patch)"
    nonconforming+=("${sha:0:7} $subj")
    warn "Commit ${sha:0:7} không đúng chuẩn Conventional Commits, tính là patch: $subj"
  fi
  rows+="| \`${sha:0:7}\` | ${subj//|/\\|} | $mark |"$'\n'
done

if [[ $explicit -eq 0 && $total -gt 0 && $skipped -eq $total ]]; then
  skip "mọi commit kể từ ${last_tag:-đầu} đều có [skip release]."
fi

levels=(patch minor major)
cargo_ver="$(awk -F'"' '/^version = "/{print $2; exit}' Cargo.toml)"
reason=""

if [[ -z "$last_tag" ]]; then
  new="$cargo_ver"
  eff="initial"
  reason="chưa có tag nào, dùng version trong Cargo.toml"
else
  base="${last_tag#v}"
  IFS=. read -r ma mi pa <<<"$base"
  if [[ "$BUMP" == auto ]]; then
    eff="${levels[$level]}"
    if [[ "$eff" == major && "$ma" == 0 ]]; then
      eff=minor
      reason="breaking change khi đang 0.x -> tăng minor (lên 1.0.0 phải làm thủ công)"
    fi
  else
    eff="$BUMP"
    reason="ghi đè thủ công bump=$BUMP"
  fi
  case "$eff" in
    major) new="$((ma + 1)).0.0" ;;
    minor) new="$ma.$((mi + 1)).0" ;;
    patch) new="$ma.$mi.$((pa + 1))" ;;
    *) echo "bump không hợp lệ: $BUMP" >&2; exit 1 ;;
  esac
  if [[ -n "$release_as" ]]; then
    if semver_gt "$release_as" "$base"; then
      new="$release_as"; eff="release-as"; reason="footer Release-As: $release_as"
    else
      warn "Release-As: $release_as không lớn hơn $base, bỏ qua."
    fi
  fi
fi

if [[ -n "$FORCE_VERSION" ]]; then
  [[ "$FORCE_VERSION" =~ $SEMVER_RE ]] || { echo "version không hợp lệ: $FORCE_VERSION" >&2; exit 1; }
  if [[ -n "$last_tag" ]] && ! semver_gt "$FORCE_VERSION" "${last_tag#v}"; then
    echo "version $FORCE_VERSION phải lớn hơn bản hiện tại ${last_tag#v}" >&2; exit 1
  fi
  if git rev-parse -q --verify "refs/tags/v$FORCE_VERSION" >/dev/null; then
    echo "tag v$FORCE_VERSION đã tồn tại" >&2; exit 1
  fi
  new="$FORCE_VERSION"; eff="manual"; reason="nhập tay version=$FORCE_VERSION"
else
  IFS=. read -r ma mi pa <<<"$new"
  while git rev-parse -q --verify "refs/tags/v$ma.$mi.$pa" >/dev/null; do
    pa=$((pa + 1))
    reason="${reason:+$reason; }tag trùng, tăng patch"
  done
  new="$ma.$mi.$pa"
fi

emit release true
emit version "$new"
emit tag "v$new"
emit prev_tag "$last_tag"
emit bump "$eff"
emit reason "$reason"

{
  echo "### Phát hành v$new"
  echo
  echo "- Tag trước: \`${last_tag:-không có}\`; mức tăng: **$eff**${reason:+ ($reason)}"
  if [[ ${#nonconforming[@]} -gt 0 ]]; then
    echo "- **Cảnh báo:** ${#nonconforming[@]} commit không đúng chuẩn Conventional Commits, được tính là patch. Nếu thực ra là feature/breaking, chạy lại workflow với \`bump\` hoặc \`version\`."
  fi
  echo
  if [[ -n "$rows" ]]; then
    echo "| Commit | Tiêu đề | Chuẩn |"
    echo "|---|---|---|"
    printf '%s' "$rows"
  fi
} >> "$SUMMARY"

echo "Version kế tiếp: v$new (tag trước: ${last_tag:-không có}, bump: $eff)" >&2

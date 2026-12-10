# TZip – notes for contributors and coding agents

Rust workspace (`crates/archive-core`, `crates/archive-cli`, `crates/archive-desktop`) plus a React/TypeScript UI in `apps/desktop-ui`. All archive logic lives in `archive-core`; the CLI, Tauri backend and UI must stay thin. See `docs/ARCHITECTURE.md`.

## Verify changes

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace            # needs apps/desktop-ui/dist (npm run build) for archive-desktop, or add --exclude archive-desktop
cd apps/desktop-ui && npm run typecheck && npm run lint && npm test && npm run build
```

## Conventions

- Never trust entry names, sizes or types from an archive: every new extraction path must go through `safe_path` and the `Engine` (`engine.rs`), and any new data copy must go through `Tracker::copy` so cancellation, progress and `SafetyLimits` apply.
- No `unwrap()`/`expect()` on user data paths; return `ArchiveError` (add an `ErrorKind` + UI strings in both languages if you add a kind).
- Passwords use `Secret`; never log or serialize them.
- Add a test for every format or security behaviour you document. Docs must describe only what is implemented.
- `rustfmt.toml` sets `max_width = 140`; files use LF endings.

## Git workflow & versioning

Chi tiết: `CONTRIBUTING.md`, `docs/RELEASING.md`. Version phát hành **do CI tính từ git tag + Conventional Commits**.

- Không commit/push thẳng vào `main` (trừ khi người dùng yêu cầu rõ). Làm việc trên nhánh `<type>/<slug>` (`feat/…`, `fix/…`, `docs/…`, `refactor/…`, `perf/…`, `test/…`, `build/…`, `ci/…`, `chore/…`), tạo từ `main` mới nhất: `git switch main && git pull --ff-only && git switch -c fix/ten-ngan`.
- Thông điệp commit **và tiêu đề PR**: `<type>(<scope>)?: <mô tả ngắn, thể mệnh lệnh>`; ví dụ `feat(ui): thêm hộp thoại X`, `fix(core): sửa đọc ZIP64`, `feat(core)!: đổi API list_archive`. Kiểm tra trước khi commit: `bash scripts/check-commit-message.sh "<thông điệp>"`. Hook: `bash scripts/setup-hooks.sh`.
- `feat` -> minor, loại khác -> patch, `!`/`BREAKING CHANGE:` -> major (minor khi còn 0.x), sai chuẩn -> patch + cảnh báo. Commit chỉ đổi `*.md`, `docs/`, `.github/`, `scripts/` không tạo release; `[skip release]` bỏ qua release.
- **Không** sửa version trong `Cargo.toml`/`tauri.conf.json`/`package.json`, **không** tạo tag/release bằng tay, không `--no-verify`, không force-push `main`.
- Chỉ push/tạo PR khi người dùng yêu cầu. Quy trình: commit -> `git push -u origin <nhánh>` -> `gh pr create --title "<đúng chuẩn>"` -> Squash and merge.
- Commit trong repo này được ký GPG (`commit.gpgsign=true` cấu hình cục bộ); không tắt ký.
- Sửa `release.yml`/`scripts/*.sh` thì kiểm tra bằng `bash -n` và chạy thử `scripts/next-version.sh` trên repo tạm.

## Environment notes

- On a Windows machine without MSVC use `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` (MinGW). Do not add `cdylib` to `archive-desktop` (MinGW export limit).
- `tauri build` runs `beforeBuildCommand` from the parent of `crates/archive-desktop`, hence `npm --prefix ../apps/desktop-ui` in `tauri.conf.json`.
- Windows PowerShell 5: `Get-Content`/`Set-Content`/`Add-Content` làm hỏng tiếng Việt (UTF-8 bị đọc như ANSI). Sửa tệp bằng công cụ edit hoặc `[IO.File]::ReadAllText/WriteAllText` với `New-Object Text.UTF8Encoding($false)`.
- Máy dev có thể không chạy được `cargo`/`rustfmt` trực tiếp trong `D:\rzip` (lỗi "could not canonicalize path"); chép repo sang ổ C (`robocopy ... /XD target node_modules .git`) rồi chạy kiểm tra ở đó.
- Build `cargo build --release -p archive-cli` **before** `tauri build`: every installer bundles `target/release/tzip[.exe]` (`hooks.nsh`, `windows/cli.wxs`, `bundle.*.files`) and registers it on PATH via `archive-shell::cli_path`. Do not use `bundle.resources` for it (tauri-build would then require the file for plain `cargo check/test`). `scripts/smoke-install-*` verify the installed `tzip` in CI; unit tests for the Unix side only run on Linux/macOS CI.
- `.cargo/config.toml` enables `+crt-static` for the Windows MSVC target so the exes run without the VC++ Redistributable. Never set `RUSTFLAGS` in CI/scripts (it overrides that `rustflags`); `scripts/check-static-crt.ps1` (CI + Release) fails if an exe imports `VCRUNTIME140.dll`/`MSVCP140.dll`.
- `scripts/e2e-gui.mjs` drives the built Windows app through WebView2 DevTools (see docs/BUILD.md).

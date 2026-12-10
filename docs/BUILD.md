# Build, kiểm thử và đóng gói

## Yêu cầu chung

- Rust stable (>= 1.85; đã thử với 1.96 MSVC).
- Trình biên dịch C (các crate `zstd-sys` và `liblzma-sys` biên dịch thư viện C đi kèm):
  - Windows: MSVC Build Tools ("Desktop development with C++"), toolchain `stable-x86_64-pc-windows-msvc`.
  - Linux: `build-essential`. macOS: Xcode Command Line Tools.
- Node.js >= 20 và npm (giao diện). Đã thử với Node 22.

Chỉ cần lõi và CLI thì không cần Node:

```bash
cargo build --release -p archive-cli       # target/release/tzip
cargo test -p archive-core -p archive-cli
```

## Phụ thuộc theo hệ điều hành cho ứng dụng desktop (Tauri 2)

| OS | Cần có |
|---|---|
| Windows 10/11 | WebView2 Runtime (có sẵn trên Windows 11; trình cài đặt NSIS cài kèm nếu thiếu). Không cần Microsoft Visual C++ Redistributable: `.cargo/config.toml` link tĩnh CRT (`+crt-static`) cho target MSVC |
| Linux (Debian/Ubuntu) | `sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf build-essential` |
| macOS | Xcode Command Line Tools |

### Kiểm tra không phụ thuộc VC++ Redistributable (Windows, toolchain MSVC)

Sau khi build release, `./scripts/check-static-crt.ps1` báo lỗi nếu `tzip.exe` hoặc `tzip-desktop.exe` còn import `VCRUNTIME140.dll`, `MSVCP140.dll`... (dùng `dumpbin /dependents` nếu có Visual Studio, nếu không thì quét chuỗi trong tệp). CI chạy script này ở job Windows và trong workflow Release. Đừng đặt biến môi trường `RUSTFLAGS` khi build: nó ghi đè `rustflags` trong `.cargo/config.toml` và làm mất liên kết tĩnh.

## Kiểm tra chất lượng

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings

cd apps/desktop-ui
npm ci
npm run typecheck && npm run lint && npm test && npm run build
```

`archive-desktop` (Tauri) nhúng giao diện đã build vào binary nên cần `apps/desktop-ui/dist` (chạy `npm run build` trước) và các phụ thuộc hệ thống ở trên. Nếu chưa có, loại nó ra khỏi lệnh cargo: `--exclude archive-desktop`.

## Chạy ứng dụng ở chế độ phát triển

```bash
cd crates/archive-desktop
../../apps/desktop-ui/node_modules/.bin/tauri dev
```

(`beforeDevCommand` tự chạy Vite ở cổng 1420.)

## Đóng gói

Build CLI **trước** (`cargo build --release -p archive-cli`, trên macOS gộp `lipo` hai kiến trúc rồi `codesign --force --sign -` như `release.yml`): bộ cài đóng gói `target/release/tzip[.exe]` (deb/rpm/AppImage: `/usr/bin/tzip` hoặc `usr/bin/tzip`; macOS: `TZip.app/Contents/MacOS/tzip`; NSIS: `windows/hooks.nsh`; MSI: `windows/cli.wxs`). Thiếu CLI thì bản NSIS báo lỗi biên dịch (`!error`), bản MSI thất bại ở bước WiX.

```bash
cd crates/archive-desktop
../../apps/desktop-ui/node_modules/.bin/tauri build            # tất cả định dạng của nền tảng hiện tại
../../apps/desktop-ui/node_modules/.bin/tauri build --bundles nsis   # chỉ NSIS (Windows)
../../apps/desktop-ui/node_modules/.bin/tauri build --no-bundle      # chỉ binary (portable)
```

Kết quả nằm ở `target/release/bundle/` (từ thư mục gốc workspace):

| Nền tảng | Gói | Ghi chú |
|---|---|---|
| Windows | `nsis/TZip_<ver>_x64-setup.exe` (cài theo người dùng, không cần quyền admin), `msi/*.msi` (cần WiX) | Bản portable: `target/release/tzip-desktop.exe` (giao diện, cần WebView2) cùng `tzip.exe` (CLI) |
| Linux | `deb/*.deb`, `appimage/*.AppImage`, `rpm/*.rpm` | Cần các gói ở bảng trên |
| macOS | `macos/TZip.app`, `dmg/*.dmg` | Chưa ký/notarize; cần chứng chỉ Apple Developer để phát hành |

Logo gốc nằm ở `logo/`: `Logo_v.png` (vuông, chỉ dùng làm icon: exe, taskbar, menu chuột phải, loại tệp `.tzip`) và `Logo.png` (ngang, dùng trong ứng dụng, README, trình cài đặt). `node scripts/make-logo.mjs` (không cần thư viện ngoài) xóa nền rồi sinh toàn bộ tài sản: `crates/archive-desktop/icons/*` (png, `icon.ico` nhiều cỡ 16-256, `icon.icns`, Square*Logo, StoreLogo) và `app-icon.png`, `crates/archive-desktop/windows/*.bmp` (ảnh NSIS/WiX), `apps/desktop-ui/public/{logo-wide,logo,favicon}.png`, `logo/Logo_banner.png`. Không cần chạy `tauri icon`. Icon trình cài đặt NSIS lấy từ `bundle.windows.nsis.installerIcon`; `tzip.exe` nhúng icon qua `crates/archive-cli/build.rs`. Tệp `.dmg`/`.msi` tự nó luôn hiện icon chung của hệ điều hành (icon tệp tùy chỉnh không đi theo tệp tải về); icon của ứng dụng bên trong lấy từ `icon.icns`/`icon.ico`.

## Cài đặt và gỡ cài đặt

- **Windows (NSIS)**: chạy `TZip_<ver>_x64-setup.exe` (cài vào thư mục của người dùng hiện tại). Gỡ cài đặt: *Settings → Apps → TZip → Uninstall*, hoặc chạy `uninstall.exe` trong thư mục cài đặt; trình gỡ tự xóa các mục menu chuột phải (hook `crates/archive-desktop/windows/hooks.nsh` gọi `tzip-desktop --shell-uninstall`, bỏ qua khi chỉ cập nhật). Hook này đã biên dịch được nhưng chưa được chạy thử gỡ cài đặt thật. Cấu hình TZip chỉ gồm lựa chọn ngôn ngữ lưu trong `localStorage` của webview.
- Trình cài đặt NSIS còn đăng ký `.tzip` (`bundle.fileAssociations` trong `tauri.conf.json`) nên nhấn đúp `.tzip` mở bằng TZip ngay sau khi cài; các loại khác bật trong ứng dụng (nút **Mở bằng TZip**).
- **Lệnh `tzip` sau khi cài** (`archive-shell::cli_path`, xem `docs/ARCHITECTURE.md`): NSIS cài `tzip.exe` vào thư mục cài đặt và hook `NSIS_HOOK_POSTINSTALL` chạy `tzip-desktop.exe --cli-register` (thêm thư mục vào `PATH` người dùng); MSI cài `tzip.exe` và thêm `[INSTALLDIR]` vào `PATH` máy (`windows/cli.wxs`); gỡ cài đặt xóa mục `PATH` (NSIS: `--shell-uninstall`; MSI: Windows Installer). Terminal đang mở không thấy `PATH` mới, cần mở terminal mới.
- **Windows (portable)**: sao chép `tzip-desktop.exe` (và `tzip.exe`); chạy `tzip path install` để thêm thư mục vào `PATH` người dùng; `tzip path uninstall` hoặc xóa tệp để gỡ.
- **Linux**: thêm kho apt/rpm của dự án (xem README, mục Cài đặt) rồi `sudo apt install tzip` / `sudo dnf install tzip`; hoặc `sudo apt install ./tzip_<ver>_amd64.deb`, hoặc `chmod +x TZip*.AppImage && ./TZip*.AppImage`. Gói deb/rpm cài thêm lệnh `tzip` vào `/usr/bin` (`bundle.linux.*.files` trong `tauri.conf.json`, cần build `archive-cli` trước `tauri build`). AppImage chứa `usr/bin/tzip`; lần mở đầu (hoặc `./TZip*.AppImage --cli-register`) chép nó sang `~/.local/share/tzip/bin`, tạo `~/.local/bin/tzip` và khối `PATH` trong `~/.profile`.
- **macOS**: kéo `TZip.app` vào Applications; gỡ bằng cách xóa ứng dụng (và `tzip path uninstall` nếu muốn xóa liên kết `~/.local/bin/tzip` cùng khối trong `~/.zprofile`). Lần mở đầu tạo `~/.local/bin/tzip` trỏ tới `TZip.app/Contents/MacOS/tzip`.
- **CLI**: giải nén `tzip` rồi chạy `tzip path install` (hoặc sao chép vào thư mục trong `PATH`).
- Ứng dụng bản release tự đăng ký lại mỗi lần mở (bỏ qua nếu người dùng đã chạy `tzip path uninstall`); bản debug (`cargo run`, `tauri dev`) không tự đăng ký.

## Tên sản phẩm và đóng gói chung cho Linux/Windows/macOS

Tên dùng nhất quán trên cả ba hệ điều hành: sản phẩm **TZip**, lệnh CLI `tzip`, ứng dụng giao diện `tzip-desktop` (hiển thị là "TZip"), định danh gói `dev.tzip.archiver`, gói `.deb` `tzip`. Nếu cần đổi tên lần nữa, các nơi định nghĩa tên là:

| Nơi | Nội dung |
|---|---|
| `crates/archive-cli/Cargo.toml` (`[[bin]] name`) và `src/main.rs` (`#[command(name = ...)]`) | tên lệnh CLI |
| `crates/archive-desktop/Cargo.toml` (`[[bin]] name`) và `tauri.conf.json` (`productName`, `mainBinaryName`, `identifier`, `title`) | tên ứng dụng, tên tệp thực thi, định danh gói |
| `apps/desktop-ui` (`index.html`, `App.tsx`, `i18n.ts` khóa `tzip.lang`, `package.json`) | tiêu đề và khóa lưu ngôn ngữ |
| `crates/archive-core/src/create.rs` | tiền tố tệp tạm `.tzip-` |

Trước khi phát hành hãy đổi `identifier` sang tên miền ngược của bạn (ví dụ `com.<tên-bạn>.tzip`), vì định danh dùng cho đăng ký ứng dụng trên Windows/macOS/Linux.

Lưu ý về trùng tên: `tzip` đã được dùng bởi gói PyPI `tzip` (công cụ TUI, cũng cài lệnh `tzip`) và bởi một trình nén Linux rất cũ (1998, tzip 1.12, không còn được bảo trì). Nếu cài cả hai lên cùng máy, lệnh sẽ xung đột; hãy kiểm tra tên trên kênh phân phối bạn định dùng (crates.io, Homebrew, winget, apt/Flathub...) trước khi đăng.

## Kiểm thử menu chuột phải

- Unit test `archive-shell` ghi registry vào nhánh tạm `HKCU\Software\TZipTest-<pid>-...` (tự xóa), nên không đụng tới menu thật của Explorer. Phần Linux chỉ kiểm tra nội dung tệp sinh ra.
- `scripts/e2e-quick.ps1 <tzip-desktop.exe> <tzip.exe> <thư-mục-tạm>` chạy ứng dụng thật đúng như Explorer: `extract-folder`, `extract-here`, chọn nhiều tệp rồi nén (3 tiến trình → 1 archive) và nén `tar.gz`, rồi kiểm tra kết quả trên đĩa.
- Hiển thị trong Explorer thật (đặc biệt bộ lọc `AppliesTo` cho tệp không phải archive) chưa được kiểm tra bằng thao tác chuột.

## Kiểm thử giao diện thật (tùy chọn, Windows)

`scripts/e2e-gui.mjs` khởi động bản `tzip-desktop.exe` đã build với cổng DevTools của WebView2, giả lập thả thư mục vào cửa sổ, tạo ZIP, mở, xem chi tiết, kiểm tra, giải nén mục đã chọn và giải nén toàn bộ rồi xác minh trên đĩa:

```powershell
node scripts/e2e-gui.mjs target\release\tzip-desktop.exe C:\Temp\tzip-e2e
```

## CI

- `.github/workflows/ci.yml`: `fmt`, `clippy`, `test` trên Ubuntu/Windows/macOS và type-check/lint/test/build giao diện.
- `.github/workflows/commit-lint.yml`: tiêu đề PR phải theo Conventional Commits.
- `.github/workflows/release.yml`: sau khi CI xanh trên `main` (hoặc chạy tay), tự tính version từ git tag, build Linux (deb/rpm/AppImage; amd64 + arm64), Windows (NSIS/MSI/portable), macOS (universal dmg) và CLI `tzip`, **cài thử NSIS, MSI, dmg và AppImage rồi gõ `tzip --version` trong terminal mới** (`scripts/smoke-install-windows.ps1`, `scripts/smoke-install-unix.sh`), tạo GitHub Release, rồi cập nhật kho apt/rpm có ký GPG trên GitHub Pages. Quy tắc version, thiết lập khóa GPG/Pages/ruleset và xử lý sự cố: [RELEASING.md](RELEASING.md).

## Kết quả đã xác minh

Xem mục "Trạng thái xác minh" trong [CHANGELOG.md](../CHANGELOG.md).

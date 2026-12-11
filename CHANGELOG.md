# Changelog

## Chưa phát hành

### Bảo mật

- Rà soát RCE/thực thi ngoài ý muốn: cờ bảo trì `--cli-register`/`--cli-unregister`/`--shell-uninstall` của `tzip-desktop` chỉ được nhận khi là đối số đầu tiên (trước đây bất kỳ đối số nào, kể cả tên tệp sau `--`); menu chuột phải trên Linux escape đúng đường dẫn ứng dụng trong script Nautilus (`'...'`) và `Exec` của Dolphin/Nemo (Desktop Entry), ghi tệp qua tệp tạm + đổi tên (không ghi xuyên symlink), từ chối đường dẫn có ký tự điều khiển; `explorer.exe` được gọi bằng đường dẫn tuyệt đối; CLI không còn in nguyên ký tự điều khiển/bidi từ tên mục (chống chèn escape terminal); CSP thêm `object-src`, `base-uri`, `form-action`, `frame-src`; TZIP giới hạn số luồng theo kích thước khối (chống dùng bộ nhớ không giới hạn từ header độc hại) và thu hẹp trần tham số Argon2id (256 MiB, 8 lượt, 8 luồng); CI: ghim action theo SHA, quyền `GITHUB_TOKEN` tối thiểu, job `cargo audit`/`npm audit`, Dependabot; thêm test đột biến (`tests/malformed.rs`) và test junction/tên Windows.

### Thêm

- Tối ưu nén `.tzip`: mức nén mới **High** (zstd 12; `--compression high`, có trong giao diện) đạt dung lượng ngang Maximum cũ trong khoảng 1/5 thời gian trên tệp nhật ký 358 MB (37,26% trong 17,3 s so với 37,77% trong 79,3 s). High/Maximum tự chọn khối 4-32 MiB theo tổng dung lượng (kết quả không phụ thuộc máy hay số luồng), bật long distance matching khi khối từ 16 MiB, và thăm dò từng khối bằng zstd mức 1 để lưu nguyên khối không nén được thay vì chạy mức nén chậm. Maximum mới nhỏ hơn 6,4% (35,34%) với RAM đỉnh cao hơn (~800 MB trên 4 luồng). Định dạng `.tzip` 1.0 không đổi (frame zstd chuẩn, tệp cũ vẫn đọc được). Thêm `scripts/bench-tzip.ps1` và ví dụ `zstd_sweep` để đo trước/sau; xem `docs/TZIP.md`.
- Phát hành tự động: workflow Release tính version từ git tag + Conventional Commits (`scripts/next-version.sh`, có dự phòng cho commit sai chuẩn và ghi đè bằng `workflow_dispatch`/`Release-As`), build Linux (deb, rpm, AppImage; amd64 + arm64), Windows (NSIS, MSI, portable), macOS (universal dmg) và CLI, tạo GitHub Release kèm `SHA256SUMS`; kho APT + RPM ký GPG trên GitHub Pages (`https://tinyactive.github.io/tzip/`); job `Commit lint`, hook `commit-msg`, `CONTRIBUTING.md`, `docs/RELEASING.md`. Gói deb/rpm cài thêm lệnh `tzip`. `tauri.conf.json` không còn khai báo `version` (lấy từ `Cargo.toml`).
- Logo TZip (`scripts/make-logo.mjs` xóa nền tự động từ `logo/`): logo ngang `Logo.png` dùng trong ứng dụng (thanh công cụ, màn hình chưa mở archive, đặt trên nền trắng để rõ ở giao diện tối), README và ảnh trình cài đặt (NSIS header/sidebar, WiX banner/dialog); logo vuông `Logo_v.png` chỉ dùng làm icon (exe, taskbar, menu chuột phải, loại tệp `.tzip`, `.icns`), với các khung nhỏ của `.ico` (16-32 px) không có lề. Trình cài đặt NSIS dùng icon TZip (`installerIcon`; trước đó là icon NSIS mặc định) và `tzip.exe` (CLI) nhúng icon qua `build.rs` (`tauri-winres`).
- Định dạng `.tzip` (container riêng, đặc tả `docs/TZIP.md`): nén/giải nén song song theo khối zstd độc lập (mặc định dùng mọi lõi CPU, đầu ra không phụ thuộc số luồng), checksum BLAKE3 theo khối và theo tệp, index cuối tệp hai bản + footer, đọc lại kiểm tra trước khi lưu (`Phase::Verifying`), mã hóa XChaCha20-Poly1305 + Argon2id (mã hóa cả tên tệp). Tích hợp `archive-core`, CLI (`--threads`, `--block-size`, `--verify`/`--no-verify`, `list --password`), GUI (chọn tzip làm mặc định, số luồng, kiểm tra sau khi nén, hỏi mật khẩu khi mở), menu chuột phải (`Nén thành .tzip`, nhận diện `.tzip`).
- `list_archive` nhận thêm tham số mật khẩu (thay đổi API); `test_archive_with_threads`; `CreateOptions.threads/block_size/verify`, `ExtractOptions.threads`; `CreateReport.warnings/threads_used/verified`.

- Liên kết tệp (nhấn đúp để mở, Windows): trình cài đặt NSIS đăng ký `.tzip`; hộp thoại **Mở bằng TZip** trong ứng dụng đặt/bỏ chương trình mặc định cho `.tzip`, `.zip`, `.tar`, `.gz`/`.tgz`, `.bz2`/`.tbz2`, `.xz`/`.txz`, `.zst`/`.tzst` chỉ trong HKCU, lưu và khôi phục chương trình cũ, đăng ký TZip ở trang Ứng dụng mặc định, và thanh nhắc một lần nếu `.tzip` chưa thuộc TZip. Trình gỡ cài đặt gỡ các liên kết này (`archive-shell::assoc`).

- Lệnh `tzip` tự có sau khi cài (Windows, macOS, AppImage): bộ cài NSIS/MSI, dmg và AppImage đóng gói kèm `tzip` và đăng ký cho người dùng hiện tại (Windows: thêm vào `PATH`; macOS/AppImage: `~/.local/bin/tzip` + khối `PATH` trong profile shell), module `archive-shell::cli_path`; lệnh mới `tzip path install|uninstall|status`, cờ `tzip-desktop --cli-register|--cli-unregister`, bản release tự sửa đăng ký mỗi lần mở; gỡ cài đặt NSIS/MSI xóa mục `PATH`. Workflow Release cài thử từng bộ cài và chạy `tzip --version` trong terminal mới (`scripts/smoke-install-*`) và `codesign` ad-hoc `tzip` sau `lipo` trên macOS.

- Archive nhiều phần (multi-volume): tạo, mở, liệt kê, kiểm tra và giải nén từ phần bất kỳ cho hai chuẩn: chia thô `.001`, `.002`… (7-Zip/WinRAR; mọi định dạng) và ZIP nhiều đĩa `.z01`… `.zip` theo APPNOTE 8.5 (WinZip; chỉ ZIP). `archive-core`: `CreateOptions.volume_size/volume_style`, `CreateReport.volumes`, `ArchiveListing.volume_count`, `ErrorKind::MissingVolume`; CLI: `create --volume-size/--volume-style`; giao diện: mục **Chia thành nhiều phần** trong hộp thoại tạo archive. Đã kiểm thử chéo với 7-Zip và WinRAR (`scripts/interop-volumes.ps1`); chưa thử với tệp do WinZip/Info-ZIP tạo.

### Xác minh trên GitHub Actions

- CI (`cargo fmt`, `clippy -D warnings`, `cargo test --workspace`, kiểm tra giao diện) đạt trên Ubuntu, Windows và macOS, kể cả các test phụ thuộc Unix trước đây chưa chạy được.
- Workflow Release đã build và phát hành `v0.1.0`: `.deb` (amd64, arm64), `.rpm` (x86_64, aarch64), AppImage, NSIS, MSI, bản portable Windows, `.dmg` universal và CLI cho Linux/macOS. Kho APT/RPM trên GitHub Pages có chữ ký GPG hợp lệ (`gpg --verify` cho `InRelease`, `Release.gpg`, `repomd.xml.asc`).
- Chưa thử cài các gói trên máy thật (ngoài kiểm tra trong CI); bản Windows/macOS chưa ký mã.

### Số đo

Một lần đo trên 255 MB tổng hợp (4 luồng logic): `.tzip` Normal 2,30 s (1 luồng) → 1,31 s (4 luồng, gồm kiểm tra sau ghi); `.tar.zst` 2,29 s; `.zip` 5,87 s. Chi tiết và điều kiện đo trong `docs/TZIP.md`.

### Sửa lỗi

- `.tar.zst`/`.zst` do TZip tạo giờ có checksum nội dung zstd; trước đây hỏng dữ liệu bên trong không bị `test`/`extract` phát hiện (kiểm thử `damaged_data_is_detected_by_test_and_extract`).
- TAR: tệp nguồn bị rút ngắn giữa lúc quét và lúc đọc từng tạo ra archive hỏng mà không báo lỗi; nay tạo thất bại và không để lại archive. Tệp lớn lên được cắt đúng kích thước đã quét kèm cảnh báo; ZIP/TZIP cảnh báo khi kích thước thay đổi (`files_changing_while_archiving_do_not_corrupt_the_archive`).
- Sau khi đổi tên archive vừa tạo, đồng bộ thư mục chứa (Unix) để bền hơn khi mất điện.
- Cài bằng NSIS/MSI, dmg hoặc AppImage không có lệnh `tzip` (chỉ có `tzip-desktop`, `tzip` không chạy được trong terminal); nay bộ cài đi kèm CLI và đăng ký vào `PATH`.

## 0.1.0 – phiên bản đầu

### Đã triển khai

- `archive-core`: tạo/liệt kê/kiểm tra/giải nén ZIP (Store, Deflate, AES-256), TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST và nén/giải nén một tệp GZ, BZ2, XZ, ZST; nhận diện định dạng theo nội dung.
- Bảo vệ: path traversal/Zip Slip, đường dẫn tuyệt đối/UNC/ổ đĩa, tên thiết bị và ADS của Windows, không tạo/đi theo symlink, ghi qua tệp tạm + đổi tên, chính sách ghi đè (bỏ qua/ghi đè/đổi tên/hỏi), giới hạn archive bomb (dung lượng, số mục, độ sâu, tỷ lệ nén).
- Tiến trình thực và hủy an toàn cho mọi tác vụ.
- CLI `tzip`: `create`, `list`, `extract`, `test`, `compress`, `decompress`, `formats`; `--quiet`, `--json`; mã thoát rõ ràng; mật khẩu qua nhắc ẩn hoặc biến môi trường.
- Ứng dụng desktop TZip (Tauri 2 + React/TypeScript): kéo thả, chọn tệp/thư mục, tạo archive, xem archive (danh sách ảo hóa, tìm kiếm, sắp xếp, chọn nhiều, chi tiết), giải nén mục đã chọn/toàn bộ, kiểm tra, mật khẩu, hỏi khi trùng tệp, tiến trình + hủy, tiếng Việt/English, chế độ sáng/tối theo hệ thống.
- Tài liệu, workflow CI/release GitHub Actions, cấu hình đóng gói Tauri (NSIS/MSI/deb/AppImage/rpm/dmg).
- Menu chuột phải kiểu WinRAR (crate `archive-shell`): nén nhanh (.zip, .tar.gz, .tar.xz, .tar.zst), "Thêm vào archive…", giải nén tại đây / vào thư mục cùng tên / vào…, kiểm tra, mở; người dùng chọn mục hiển thị và chế độ menu con; Windows (registry HKCU), Linux (Dolphin/Nemo/Nautilus); hộp thoại cài đặt trong ứng dụng và lệnh `tzip shell install|uninstall|status`; gom nhiều tệp được chọn thành một tác vụ.

### Chưa hỗ trợ / giới hạn

7Z, RAR, chia volume, mã hóa TAR, khôi phục symlink/hard link, menu chuột phải trên macOS; chạy một tác vụ tại một thời điểm trong GUI; thời gian ZIP theo UTC. Xem README và `docs/`.

### Trạng thái xác minh (máy phát triển Windows 11 x64, toolchain `stable-x86_64-pc-windows-gnu` 1.100.1)

Đã chạy và đạt:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` (cả `archive-core`/`archive-cli` với target `x86_64-unknown-linux-gnu`)
- `cargo test --workspace`: 57 test Rust (4 unit + 25 round-trip + 15 bảo mật trong `archive-core`, 8 kiểm thử tích hợp CLI, 2 unit test CLI, 3 backend desktop)
- `npm run typecheck`, `npm run lint`, `npm test` (9 test), `npm run build` trong `apps/desktop-ui`
- Kiểm thử giao diện thật `scripts/e2e-gui.mjs` (28 bước, gồm hộp thoại menu chuột phải): thả thư mục, tạo ZIP, mở, xem chi tiết, kiểm tra, giải nén mục đã chọn và toàn bộ, hộp thoại hỏi khi trùng tệp, tạo ZIP có mật khẩu, nhập sai/đúng mật khẩu
- `tauri build --bundles nsis` tạo `TZip_0.1.0_x64-setup.exe` (2,7 MiB) và bản portable `tzip-desktop.exe` + `tzip.exe` (CLI)
- Thử tải lớn: 2,2 GB dữ liệu ngẫu nhiên (buộc đường ZIP64) qua ZIP, TAR.ZST, TAR.XZ: tạo → kiểm tra → giải nén → SHA-256 khớp; bộ nhớ đỉnh đo được 5–13 MiB. Thời gian tạo trên máy phát triển: ZIP (Deflate 6) 60 s, TAR.ZST (mức 3) 8,5 s, TAR.XZ (mức Fast) 558 s; giải nén 2–4 s (đọc từ cache hệ điều hành). Đây chỉ là số đo một lần, không phải cam kết hiệu năng.

**Chưa xác minh:**

- Chạy test trên Linux và macOS thực (mới `check`/`clippy` cho Linux; các test phụ thuộc symlink của Unix trong `security.rs` chưa được chạy vì máy phát triển là Windows).
- Build với toolchain MSVC, gói MSI, `.deb`, AppImage, `.dmg`; cài đặt thật bằng `TZip_0.1.0_x64-setup.exe` (đã tạo nhưng chưa chạy cài đặt/gỡ cài đặt).
- Các workflow GitHub Actions (`ci.yml`, `release.yml`).
- Ký mã (code signing) và notarize macOS.
- Menu chuột phải: Linux (Dolphin/Nemo/Nautilus) mới chỉ kiểm tra nội dung tệp sinh ra, chưa thử trên máy Linux thật; Windows chỉ kiểm tra bằng unit test registry (nhánh tạm) và chạy thật ứng dụng với đúng tham số Explorer truyền (`scripts/e2e-quick.ps1`, 11/11 bước), chưa thao tác chuột trong Explorer; menu mới của Windows 11 chưa hỗ trợ (dùng Hiện thêm tùy chọn); hook gỡ NSIS chưa chạy thử gỡ cài đặt.

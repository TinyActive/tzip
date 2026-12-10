<p align="center"><img src="logo/Logo_banner.png" alt="TZip" width="320" /></p>

# TZip

Phần mềm nén và giải nén đa nền tảng viết bằng Rust. Gồm ba phần dùng chung một lõi:

| Thành phần | Mô tả |
|---|---|
| `archive-core` | Thư viện Rust: tạo, liệt kê, kiểm tra và giải nén an toàn |
| `tzip` (`archive-cli`) | Công cụ dòng lệnh dùng chung `archive-core` |
| **TZip** / `tzip-desktop` (`archive-desktop` + `apps/desktop-ui`) | Ứng dụng desktop Tauri 2 + React/TypeScript (mặc định tiếng Việt, có tiếng Anh) |

Mọi thao tác chạy cục bộ: không telemetry, không tài khoản, không gửi tệp hay mật khẩu đi đâu.

[![CI](https://github.com/TinyActive/tzip/actions/workflows/ci.yml/badge.svg)](https://github.com/TinyActive/tzip/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/TinyActive/tzip)](https://github.com/TinyActive/tzip/releases/latest)

## Cài đặt

Bản mới được build và phát hành **tự động** mỗi khi mã nguồn thay đổi; luôn lấy bản mới nhất ở [Releases](https://github.com/TinyActive/tzip/releases/latest). Trang kho cài đặt cho Linux: <https://tinyactive.github.io/tzip/>.

### Debian / Ubuntu (apt, amd64 và arm64)

Yêu cầu Ubuntu 22.04+ hoặc Debian 12+ (cần `libwebkit2gtk-4.1`). Thêm kho một lần, sau đó cài và cập nhật như gói bình thường:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://tinyactive.github.io/tzip/tzip-archive-keyring.gpg | sudo tee /etc/apt/keyrings/tzip.gpg >/dev/null
echo "deb [signed-by=/etc/apt/keyrings/tzip.gpg] https://tinyactive.github.io/tzip/apt stable main" | sudo tee /etc/apt/sources.list.d/tzip.list
sudo apt update
sudo apt install tzip
```

Dòng `deb ...` ở trên cũng có thể dán thẳng vào `/etc/apt/sources.list` (khuyến nghị dùng tệp riêng trong `sources.list.d`). Định dạng deb822: tải [tzip.sources](https://tinyactive.github.io/tzip/apt/tzip.sources) vào `/etc/apt/sources.list.d/`.

Cập nhật: `sudo apt update && sudo apt upgrade`. Gỡ: `sudo apt remove tzip` (và `sudo rm /etc/apt/sources.list.d/tzip.list /etc/apt/keyrings/tzip.gpg` để bỏ kho).

### Fedora (rpm, x86_64 và aarch64)

```bash
sudo curl -fsSL -o /etc/yum.repos.d/tzip.repo https://tinyactive.github.io/tzip/rpm/tzip.repo
sudo dnf install tzip
```

Cập nhật: `sudo dnf upgrade tzip`. Gỡ: `sudo dnf remove tzip`. Gói rpm cần `webkit2gtk4.1` nên chạy trên Fedora hiện hành; RHEL/Rocky/Alma 9 chưa có thư viện này nên **chưa được hỗ trợ**; openSUSE chưa được kiểm tra.

Gói `tzip` cài cả ứng dụng giao diện (`tzip-desktop`, mục "TZip" trong menu ứng dụng) và lệnh `tzip` (`/usr/bin/tzip`).

### Linux khác (AppImage)

Tải `TZip_<version>_amd64.AppImage` ở Releases, rồi `chmod +x TZip_*.AppImage && ./TZip_*.AppImage`. AppImage có kèm lệnh `tzip`: lần đầu mở ứng dụng, TZip chép nó vào `~/.local/share/tzip/bin`, tạo liên kết `~/.local/bin/tzip` và thêm `~/.local/bin` vào `PATH` trong `~/.profile` (bỏ qua nếu đã cài gói deb/rpm). Không muốn mở giao diện: `./TZip_*.AppImage --cli-register`. Mở terminal mới để dùng `tzip`.

### Windows

Tải `TZip_<version>_x64-setup.exe` (cài theo người dùng, không cần quyền admin) hoặc `TZip_<version>_x64_en-US.msi` ở Releases. Cả hai cài kèm `tzip.exe` cạnh ứng dụng và **tự thêm thư mục cài đặt vào `PATH`** (bản NSIS: `PATH` của người dùng; bản MSI: `PATH` của máy), nên mở **cửa sổ terminal mới** là gõ được `tzip`. Gỡ cài đặt xóa mục `PATH` này. Bản portable: `TZip_<version>_windows-x64-portable.zip` (`tzip-desktop.exe` + `tzip.exe`); chạy `tzip path install` để thêm thư mục đó vào `PATH` của người dùng. Không cần cài thêm Microsoft Visual C++ Redistributable (CRT được link tĩnh vào `tzip.exe` và `tzip-desktop.exe`). Windows có thể hiện cảnh báo SmartScreen vì bản phát hành chưa ký mã (code signing): chọn *More info -> Run anyway*.

### macOS

Tải `TZip_<version>_universal.dmg` (Intel và Apple Silicon), kéo TZip vào Applications. Bản phát hành chưa ký/notarize nên lần đầu có thể bị chặn: chuột phải ứng dụng -> *Open*, hoặc chạy `xattr -dr com.apple.quarantine /Applications/TZip.app`. Lệnh `tzip` nằm trong `TZip.app/Contents/MacOS/tzip`; lần đầu mở ứng dụng, TZip tạo liên kết `~/.local/bin/tzip` và thêm `~/.local/bin` vào `PATH` trong `~/.zprofile` (không cần quyền admin). Không muốn mở giao diện: `/Applications/TZip.app/Contents/MacOS/tzip path install`. Mở terminal mới để dùng `tzip`. Shell khác zsh/bash (ví dụ fish) cần tự thêm `~/.local/bin` vào `PATH`.

### Chỉ dòng lệnh (`tzip`)

Tải `tzip-<version>-<hệ điều hành>-<kiến trúc>.tar.gz` (hoặc dùng gói apt/rpm ở trên), giải nén rồi chạy `./tzip path install` để đăng ký lệnh cho người dùng hiện tại (Windows: `PATH` người dùng; macOS/Linux: `~/.local/bin` + profile của shell), hoặc tự chép `tzip` vào thư mục trong `PATH`. Hoặc build từ mã nguồn: `cargo install --path crates/archive-cli`.

Quản lý đăng ký: `tzip path status` (có mở được trong terminal mới không), `tzip path uninstall` (gỡ và không tự đăng ký lại khi mở ứng dụng), `tzip path install` (đăng ký lại; `--force` để thay một `~/.local/bin/tzip` không phải của TZip).

### Kiểm tra tính toàn vẹn

Mỗi release có tệp `SHA256SUMS`: `sha256sum -c SHA256SUMS --ignore-missing`. Kho apt/rpm được ký GPG (vân tay khóa hiển thị ở trang kho cài đặt).

## Tính năng

- Nén nhiều tệp/thư mục, kéo thả hoặc chọn bằng hộp thoại; chọn định dạng, mức nén, vị trí lưu, có/không lưu thư mục gốc.
- Mở archive và xem danh sách (tên, kích thước gốc/nén, thời gian sửa đổi, CRC, quyền) **mà không giải nén**; tìm kiếm, sắp xếp, chọn nhiều mục.
- Giải nén toàn bộ hoặc các mục đã chọn; chính sách khi tệp đã tồn tại: hỏi / bỏ qua / ghi đè / đổi tên.
- Kiểm tra tính toàn vẹn (CRC của ZIP, checksum của gzip/bzip2/xz/zstd, đọc trọn luồng TAR).
- Tiến trình thực (bytes, số mục, tốc độ, thời gian còn lại) và **hủy được** mọi tác vụ.
- Xử lý theo luồng (streaming): không đọc cả tệp vào RAM.
- **.tzip**: nén và giải nén **song song** trên nhiều lõi theo mặc định (cả nhiều tệp lẫn một tệp lớn), tự đọc lại kiểm tra archive trước khi lưu, phát hiện chính xác khối/tệp hỏng và vẫn giải nén phần còn lại, có mật khẩu (mã hóa cả tên tệp).
- **Menu chuột phải** (kiểu WinRAR): tệp thường/thư mục hiện "Nén thành .zip / .tar.gz / …" và "Thêm vào archive…"; tệp nén hiện "Giải nén tại đây / vào thư mục cùng tên / vào… / Kiểm tra / Mở bằng TZip". Người dùng chọn mục nào hiện và có gộp trong menu con "TZip" hay không (nút **Menu chuột phải** trên thanh công cụ hoặc `tzip shell install`). Xem mục bên dưới.
- Bảo vệ: path traversal/Zip Slip, đường dẫn tuyệt đối/UNC/ổ đĩa, tên thiết bị Windows, symlink, archive bomb (giới hạn dung lượng, số mục, độ sâu, tỷ lệ nén). Xem [docs/SECURITY.md](docs/SECURITY.md).
- **Archive nhiều phần (multi-volume)**: chia archive thành các tệp có dung lượng tối đa tùy chọn và mở/kiểm tra/giải nén lại từ phần bất kỳ. Hai chuẩn: chia thô `.001`, `.002`… (7-Zip, WinRAR; mọi định dạng) và ZIP nhiều đĩa `.z01`… `.zip` (WinZip; chỉ ZIP). Xem [docs/FORMATS.md](docs/FORMATS.md#archive-nhiều-phần-multi-volume).
- ZIP mã hóa AES-256 (tạo và giải nén). Có thể đọc ZIP dùng ZipCrypto cũ nhưng TZip **không tạo** ZipCrypto.

## Định dạng

| Định dạng | Tạo | Đọc/giải nén | Ghi chú |
|---|:-:|:-:|---|
| ZIP | Có | Có | Store/Deflate khi tạo; đọc thêm bzip2/zstd; AES-256 |
| **TZIP** (`.tzip`) | Có | Có | Định dạng riêng: nén/giải nén song song nhiều lõi mặc định, BLAKE3, đọc lại kiểm tra, mã hóa XChaCha20-Poly1305; chỉ TZip mở được. Xem [docs/TZIP.md](docs/TZIP.md) |
| TAR | Có | Có | |
| TAR.GZ / TGZ | Có | Có | |
| TAR.BZ2 / TBZ2 | Có | Có | |
| TAR.XZ / TXZ | Có | Có | |
| TAR.ZST | Có | Có | |
| GZ, BZ2, XZ, ZST | Có | Có | Một tệp (không phải archive nhiều tệp) |

Chưa hỗ trợ: 7Z, RAR (kể cả volume `.part1.rar`/`.r00`/`.7z.001` của chúng), bản ghi khôi phục (sửa lỗi) cho TZIP, mã hóa TAR, khôi phục symlink/hard link, menu chuột phải trên macOS. Chi tiết: [docs/FORMATS.md](docs/FORMATS.md).

## Hệ điều hành

Mã nguồn được viết để chạy trên Windows 10/11, Linux và macOS. Trạng thái xác minh thực tế (xem [docs/BUILD.md](docs/BUILD.md)):

- Windows 10/11 x64: đã build, chạy test và chạy thử giao diện trên máy phát triển (toolchain `x86_64-pc-windows-msvc`).
- Linux, macOS: `archive-core` và `archive-cli` đã được `cargo check`/`clippy` cho target `x86_64-unknown-linux-gnu`. Workflow CI (`.github/workflows/ci.yml`) build/test trên Ubuntu, Windows và macOS mỗi lần đẩy lên GitHub; xem trạng thái ở huy hiệu CI phía trên. Gói cài đặt Linux/macOS/Windows do workflow Release build, **chưa được thử cài trên máy thật** ngoài môi trường CI. Workflow Release cài thử NSIS, MSI, dmg và AppImage trên máy chạy CI và gõ `tzip --version` trong một terminal mới trước khi phát hành (`scripts/smoke-install-*`).

## Dùng nhanh

### Giao diện

```text
Kéo thả tệp/thư mục vào cửa sổ  ->  "Tạo archive"  ->  chọn định dạng/mức nén/vị trí  ->  "Bắt đầu"
"Mở archive" (Ctrl+O)           ->  chọn mục          ->  "Giải nén" (Ctrl+E)
```

Phím tắt: `Ctrl+O` mở, `Ctrl+E` giải nén, `Ctrl+T` kiểm tra, `Ctrl+Shift+N` tạo archive, `Ctrl+A` chọn tất cả, phím mũi tên/Space trong danh sách.

### Nhấn đúp để mở (liên kết tệp)

Trình cài đặt Windows tự đặt TZip làm chương trình mở tệp `.tzip` (theo người dùng, không cần quyền admin). Với bản portable hoặc loại tệp khác: nút **Mở bằng TZip** trên thanh công cụ (hoặc thanh nhắc hiện lần đầu nếu `.tzip` chưa thuộc TZip) mở hộp thoại chọn loại tệp (`.tzip`, `.zip`, `.tar.gz`...) rồi **Áp dụng**; **Bỏ chọn** một loại đã đặt để trả về chương trình trước đó. Windows không cho ứng dụng tự chiếm loại tệp mà người dùng đã chọn chương trình khác trước đó (bảo vệ `UserChoice`): các loại đó được báo rõ kèm nút **Mở cài đặt Windows** (trang Ứng dụng mặc định của TZip) để xác nhận bằng một lần bấm.

### Menu chuột phải

Mở ứng dụng → **Menu chuột phải** → chọn các mục muốn hiển thị → **Áp dụng** (**Gỡ bỏ** để xóa). Tương đương dòng lệnh:

```bash
tzip shell install                                   # bộ mục mặc định, menu con "TZip"
tzip shell install --items extract_here,extract_folder,compress_zip --no-cascade --lang en
tzip shell status
tzip shell uninstall
```

Mục nén/giải nén chạy ngay (không hỏi) giống WinRAR: chọn nhiều tệp rồi "Nén thành .zip" tạo **một** archive chứa tất cả; "Giải nén tại đây" với tệp trùng sẽ hỏi bạn; mật khẩu được hỏi khi archive có mã hóa; cửa sổ tự đóng khi xong nếu không có lỗi hay mục bị bỏ qua.

- **Windows**: ghi vào `HKCU\Software\Classes` (không cần quyền quản trị, không đổi chương trình mặc định của `.zip`...). Trên Windows 11 các mục nằm trong **"Hiện thêm tùy chọn"** (Shift+F10); menu mới của Windows 11 cần gói MSIX/COM nên chưa hỗ trợ. Trình gỡ cài đặt NSIS tự xóa các mục này.
- **Linux**: Dolphin (service menu), Nemo (actions), Nautilus (scripts) trong `~/.local/share`. Các trình quản lý tệp này không ẩn được mục nén khi chọn tệp archive.
- **macOS**: chưa hỗ trợ.

### Dòng lệnh

```bash
tzip create --format zip --output backup.zip ./Documents ./Photos
tzip create --format tar.gz --compression normal --output backup.tar.gz ./data
tzip create --output backup.tzip ./Documents ./Photos            # song song, tự kiểm tra sau khi nén
tzip create --output big.tzip --threads 8 --block-size 8M ./data   # tùy chỉnh số luồng/khối
tzip create --output secret.tzip --password ./Documents           # mã hóa (tên tệp cũng được mã hóa)
tzip create --output backup.zip --volume-size 100M ./data          # backup.zip.001, .002… (7-Zip/WinRAR)
tzip create --output backup.zip -v 700M --volume-style zip ./data  # backup.z01… backup.zip (WinZip)
tzip list backup.zip
tzip extract backup.zip.002 --output ./restored             # phần bất kỳ của bộ
tzip extract backup.zip --output ./restored
tzip extract backup.zip --output ./restored --include "docs/*"
tzip test backup.zip
tzip compress --format gz --input report.log --output report.log.gz
tzip decompress report.log.gz --output report.log
tzip formats
```

Các bộ cài (NSIS/MSI, dmg, AppImage, deb/rpm) tự đăng ký lệnh `tzip` (xem mục Cài đặt); với bản portable hoặc tar.gz dùng `tzip path install`, hoặc `cargo install --path crates/archive-cli`. Ứng dụng giao diện là `tzip-desktop` (hoặc dùng trình cài đặt/shortcut "TZip").

Tùy chọn chung: `--quiet`, `--json`, `--help`, `--version`. Mật khẩu **không** nhận qua tham số dòng lệnh: dùng `--password` (nhập ẩn) hoặc `--password-env VAR`.

Với `.tzip`: `--threads N` (mặc định: số lõi CPU), `--block-size` (64K–64M), `--verify`/`--no-verify` (mặc định bật cho tzip), cũng có `--threads` ở `extract`/`test`; `list` cần `--password` nếu archive có mật khẩu.

Mã thoát: `0` thành công · `1` lỗi · `2` sai cú pháp · `3` hoàn tất nhưng có mục lỗi · `4` archive hỏng · `130` bị hủy (Ctrl+C).

Mặc định **không ghi đè** tệp có sẵn: `create`/`compress`/`decompress` báo lỗi nếu đích đã tồn tại (dùng `--overwrite`); `extract` bỏ qua tệp trùng và liệt kê chúng (`--on-conflict skip|rename|overwrite|ask`).

## Build

```bash
cargo test --workspace                       # lõi + CLI + backend desktop
cargo run -p archive-cli -- --help
cd apps/desktop-ui && npm ci && cd ../..     # giao diện
cd crates/archive-desktop && ../../apps/desktop-ui/node_modules/.bin/tauri build
```

Hướng dẫn đầy đủ, cài đặt/gỡ cài đặt và đóng gói: [docs/BUILD.md](docs/BUILD.md). Kiến trúc: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Đóng góp và phát hành

- Làm việc trên nhánh `<type>/<slug>` (ví dụ `feat/rpm-repo`), mở PR vào `main`, **squash merge**. Commit và **tiêu đề PR** theo [Conventional Commits](https://www.conventionalcommits.org/): `feat(ui): ...`, `fix(core): ...`, `docs: ...`; thay đổi phá vỡ tương thích dùng `feat(core)!: ...`. Cài hook kiểm tra bằng `bash scripts/setup-hooks.sh`.
- Version **tự động**: sau khi CI xanh trên `main`, workflow Release tính version từ git tag (`feat` -> minor, loại khác -> patch, breaking -> major, sai chuẩn -> patch kèm cảnh báo), build mọi nền tảng, tạo GitHub Release và cập nhật kho apt/rpm. Không sửa version trong code.
- Chi tiết, cách xử lý commit sai chuẩn và thiết lập một lần cho chủ repo: [CONTRIBUTING.md](CONTRIBUTING.md), [docs/RELEASING.md](docs/RELEASING.md).

## Giới hạn đã biết

- Thời gian sửa đổi trong ZIP do TZip ghi/đọc theo UTC (chuẩn ZIP không lưu múi giờ); công cụ khác có thể hiển thị lệch theo múi giờ.
- Phiên bản đầu chạy một tác vụ tại một thời điểm trong giao diện.
- Không chống được kẻ tấn công cục bộ đang đua (race) thay đổi chính thư mục đích trong lúc giải nén; xem mục TOCTOU trong [docs/SECURITY.md](docs/SECURITY.md).
- Tên tệp không phải UTF-8 (Unix) được chuyển lossy sang UTF-8 khi nén.

## Giấy phép

MIT. Danh sách thư viện và giấy phép: [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).

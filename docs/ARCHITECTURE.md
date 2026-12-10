# Kiến trúc

## Tổng quan

```text
tzip/
├── Cargo.toml                  Cargo workspace
├── crates/
│   ├── archive-core/           Toàn bộ nghiệp vụ archive (thư viện Rust)
│   ├── archive-cli/            Binary `tzip` (clap), dùng archive-core
│   ├── archive-shell/          Tích hợp menu chuột phải (registry Windows, Dolphin/Nemo/Nautilus) và đăng ký lệnh `tzip` vào PATH
│   └── archive-desktop/        Backend Tauri 2: lớp lệnh mỏng bọc archive-core
├── apps/desktop-ui/            React + TypeScript + Vite (chỉ giao diện)
├── logo/                       Logo gốc (Logo_v.png vuông cho icon, Logo.png ngang cho giao diện/README)
├── scripts/                    make-logo.mjs, e2e-gui.mjs
└── docs/
```

Nguyên tắc: **mọi logic đọc/ghi/nén/giải nén/kiểm tra/bảo vệ hệ thống tệp nằm trong `archive-core`**. CLI và backend Tauri chỉ chuyển tham số, hiển thị tiến trình và kết quả. Frontend không chứa thuật toán nén và không đọc tệp người dùng; nó chỉ gọi lệnh Tauri.

## archive-core

| Module | Vai trò |
|---|---|
| `format` | `ArchiveFormat`, nhận diện định dạng bằng magic number (và khối giải nén đầu tiên để phân biệt `.gz` với `.tar.gz`), phần mở rộng chỉ là gợi ý |
| `options` | `CreateOptions`, `ExtractOptions`, `CompressionLevel` (ánh xạ sang mức của từng codec), `SafetyLimits`, `OverwritePolicy`, `Secret` (mật khẩu không bao giờ in/serialize) |
| `control` | `CancellationToken`, `Control` (hủy, callback tiến trình, callback xung đột), `Progress`, `Tracker` (tính tốc độ/ETA, giới hạn tần suất 10 Hz, vòng sao chép có thể hủy) |
| `safe_path` | `sanitize_entry_path`: chặn tuyệt đối/UNC/ổ đĩa/`..`/NUL và (chế độ nghiêm ngặt) quy tắc tên Windows |
| `sources` | Duyệt thư mục nguồn khi tạo archive, không theo symlink, phát hiện trùng tên |
| `create` | Tạo ZIP (store/deflate, AES-256), TZIP và TAR (+codec); ghi vào tệp tạm cùng thư mục, (tùy chọn) đọc lại kiểm tra, rồi đổi tên; với `volume_size` thì cắt tệp tạm thành các phần (`volume`) trước khi đổi tên |
| `tzip` | Định dạng `.tzip`: `spec` (bố cục), `crypto` (Argon2id + XChaCha20-Poly1305), `writer` (nén song song), `reader` (index + giải nén song song); xem [TZIP.md](TZIP.md) |
| `volume` | Archive nhiều phần: `naming` (tên phần, tìm cả bộ từ phần bất kỳ), `reader` (`MultiReader`: Read + Seek trên nhiều tệp, dùng cho mọi driver đọc), `split` (cắt tệp tạm thành các phần rồi đổi tên cả bộ), `zipspan` (ZIP nhiều đĩa APPNOTE 8.5: ghi lại số đĩa/offset khi ghi, dựng danh mục trung tâm ảo khi đọc) |
| `codec` | Bộ giải mã/mã hóa gzip, bzip2, xz, zstd dạng luồng |
| `stream` | `compress_file` / `decompress_file` cho GZ/BZ2/XZ/ZST |
| `engine` | Động cơ đọc dùng chung cho `list`, `test`, `extract` (driver ZIP, TZIP, TAR, luồng đơn) |
| `report` | Cấu trúc báo cáo `serde::Serialize` dùng cho CLI `--json` và GUI |
| `error` | `ArchiveError` có phân loại (`ErrorKind`) và `ErrorInfo` để truyền sang giao diện |

API công khai (`lib.rs`): `create_archive`, `list_archive`, `test_archive`, `extract_archive`, `compress_file`, `decompress_file`, `detect_format`, `default_extract_dir`.

### Luồng xử lý giải nén

1. `detect_format` đọc magic number của tệp (qua `volume::open_input`: nếu là một phần của archive nhiều phần thì đọc cả bộ như một luồng).
2. `Engine` được tạo với `Mode::Extract`. Với ZIP, đọc trước metadata của mọi mục (không đọc dữ liệu) để biết tổng số mục/bytes và kiểm tra giới hạn số mục. Với TAR, đọc tuần tự qua bộ giải nén dạng luồng.
3. Với mỗi mục, `Engine::plan` quyết định: bỏ qua (không được chọn, liên kết, tệp đặc biệt), tạo thư mục, hoặc cần đọc dữ liệu của tệp (đã giải quyết xung đột theo chính sách).
4. `Engine::consume` sao chép dữ liệu vào **tệp tạm trong thư mục đích**, áp giới hạn dung lượng/tỷ lệ nén trên số byte thực sự đọc ra (không tin header), rồi mới `persist` (đổi tên). Tệp lỗi/bị hủy không để lại tệp dở.
5. Lỗi độc lập của từng mục (đường dẫn không an toàn, CRC sai trong ZIP, xung đột) vào `ExtractReport.failed/skipped` và việc giải nén tiếp tục. Lỗi nghiêm trọng (hủy, vượt giới hạn, sai mật khẩu, luồng TAR hỏng) trả `Err`.

### Song song (TZIP)

Chỉ `tzip/` dùng nhiều luồng (`std::thread::scope` + kênh có giới hạn, không thêm thư viện). Luồng gọi vẫn là nơi duy nhất chạm vào `Tracker` (tiến trình, hủy, giới hạn) và vào `Engine` (`plan`/`consume`); các luồng công nhân chỉ hash/nén/giải nén/mã hóa các khối và trả kết quả theo thứ tự. Mọi lỗi và việc hủy được truyền về luồng gọi, các luồng còn lại dừng và được `join` trước khi hàm trả về. Sau khi ghi xong, `create` chạy lại `Engine` ở chế độ `Test` trên tệp tạm (`Phase::Verifying`) trước khi đổi tên.

### Tiến trình & hủy

`Control` được truyền vào mọi thao tác. `Tracker::copy` kiểm tra `CancellationToken` sau mỗi khối 256 KiB và phát `Progress` tối đa ~10 lần/giây. Phần trăm chỉ hiển thị khi tính được đáng tin: tổng bytes đã biết (tạo archive, giải nén ZIP) hoặc tỷ lệ byte nén đã đọc trên kích thước tệp (TAR/luồng). Ngược lại `fraction = None` và giao diện hiện thanh không xác định.

## archive-cli

`clap` derive. Mỗi lệnh gọi trực tiếp một hàm của `archive-core`. Ctrl+C đặt `CancellationToken` (lần hai thoát ngay). Tiến trình chỉ vẽ khi stderr là terminal và không có `--quiet/--json`.

## archive-desktop (Tauri 2)

- Mỗi lệnh dài (`open_archive`, `run_create`, `run_extract`, `run_test`) nhận `job_id` và một `tauri::ipc::Channel<JobEvent>`; chạy trong `spawn_blocking` nên không chặn UI; tiến trình đẩy qua channel (không polling).
- Hỏi khi trùng tệp (`OverwritePolicy::Ask`): callback của lõi chạy trên luồng làm việc, gửi `JobEvent::Conflict` qua channel và chờ lệnh `resolve_conflict` bằng `mpsc`.
- `cancel_job` đặt token (và hủy lời nhắc xung đột đang chờ).
- Không truyền nội dung tệp qua IPC, chỉ metadata và tiến trình.
- Quyền (`capabilities/default.json`): `core:default`, `dialog:allow-open/save`, `opener:allow-reveal-item-in-dir`. Không cấp plugin `fs` hay `shell` cho frontend. CSP chỉ cho phép tài nguyên cục bộ và IPC.

## archive-shell và hành động menu chuột phải

`archive-shell::assoc` (Windows) quản lý liên kết tệp mặc định: `assoc_status` (đọc chương trình đang mở từng đuôi: `UserChoice` rồi `HKEY_CLASSES_ROOT`), `assoc_apply`/`assoc_remove` (ghi/khôi phục khóa HKCU, báo các đuôi bị Windows giữ lại), `open_default_apps_settings`. Backend Tauri chỉ bọc lại bằng các lệnh `assoc_get/apply/remove/open_settings`; giao diện là `AssocDialog` và thanh nhắc ở `App.tsx`.

`archive-shell` chỉ **đăng ký** mục menu; mục nào cũng chạy `tzip-desktop <hành động> [--format F] -- <đường dẫn>` (`compress`, `compress-dialog`, `extract-here`, `extract-folder`, `extract-to`, `test`, `open`). Không có logic nén trong shell extension.

- Windows: `*\shell\TZip` (kèm `AppliesTo` loại trừ đuôi archive), `Directory\shell\TZip`, `SystemFileAssociations\<đuôi>\shell\TZip` cho các đuôi archive; chế độ gộp dùng `SubCommands`. Mỗi lần cài là thay thế hoàn toàn (gỡ khóa `TZip*` cũ rồi ghi lại).
- Explorer chạy **một tiến trình cho mỗi tệp được chọn**. `tauri-plugin-single-instance` chuyển các lần gọi sau về tiến trình đầu; backend gom các hành động giống nhau trong 600 ms (`launch::merge_action`) rồi báo frontend (`quick-actions`), nên chọn nhiều tệp vẫn thành một archive/một hàng đợi giải nén tuần tự.
- Frontend lấy hành động bằng `take_quick_actions` (kéo, không mất sự kiện khi webview chưa sẵn sàng) và chạy qua đúng các lệnh `run_create/run_extract/run_test` như thao tác thủ công. Tiến trình khởi động chỉ để chạy `compress`/`extract-here`/`extract-folder` sẽ tự thoát khi hoàn tất sạch.

### Đăng ký lệnh `tzip` (`archive-shell::cli_path`)

Bộ cài mang theo `tzip` cạnh `tzip-desktop`; module này đăng ký nó cho **người dùng hiện tại** (không cần quyền admin, idempotent) để terminal mới gõ được `tzip`:

- Windows: thêm thư mục chứa `tzip.exe` vào `HKCU\Environment\Path` (giữ kiểu `REG_EXPAND_SZ`, so sánh không phân biệt hoa thường/dấu `\` cuối, bỏ qua nếu đã có trong `PATH` máy do MSI thêm) rồi phát `WM_SETTINGCHANGE`.
- macOS và AppImage: liên kết `~/.local/bin/tzip` (AppImage: tới bản sao `~/.local/share/tzip/bin/tzip` vì điểm gắn AppImage chỉ tạm thời) và khối `# >>> tzip >>>` trong `~/.zprofile` (macOS) hoặc `~/.profile` (Linux) cùng các profile đăng nhập đã có. Không ghi đè `tzip` của chương trình khác nếu không có `--force`; bỏ qua nếu `/usr/bin/tzip` (deb/rpm) đã tồn tại.
- Điểm gọi: hook NSIS (`--cli-register` sau khi cài, `--shell-uninstall` khi gỡ), WiX fragment `windows/cli.wxs` cho MSI, mỗi lần mở ứng dụng bản release (sửa lại nếu mất), và `tzip path install|uninstall|status`. `tzip path uninstall` ghi tệp đánh dấu (`%APPDATA%\TZip` hoặc `~/.config/tzip`) để lần mở ứng dụng sau không tự đăng ký lại.

## apps/desktop-ui

React 19 + TypeScript (strict) + Vite. `App.tsx` điều phối; `components/` gồm thanh công cụ, danh sách nguồn, trình xem archive (danh sách ảo hóa, chọn nhiều bằng chuột/bàn phím, bảng chi tiết), hộp thoại tạo/giải nén/mật khẩu/xung đột/kết quả, bảng tiến trình. `i18n.ts` chứa từ điển `vi` (mặc định) và `en`; kiểu TypeScript buộc hai từ điển đủ khóa như nhau.

## Quyết định kỹ thuật

| Quyết định | Lý do |
|---|---|
| Container `.tzip` riêng | ZIP không nén song song được một tệp lớn và chỉ có CRC32; TAR không có checksum dữ liệu. Khối độc lập + BLAKE3 + index cuối tệp giải quyết cả hai; bù lại công cụ ngoài không mở được |
| `blake3`, `argon2`, `chacha20poly1305`, `zeroize`, `getrandom` | Băm nhanh nhiều GB/s, mã hóa AEAD và KDF từ các crate RustCrypto đã được kiểm định; không tự viết thuật toán |
| Crate `zip` 9 | Bản duy trì tích cực, hỗ trợ ZIP64, AES-256, Deflate/Bzip2/Zstd, giải mã ZipCrypto. Chỉ dùng API an toàn; tự kiểm tra đường dẫn thay vì tin `enclosed_name` |
| `tar`, `flate2`, `bzip2`, `liblzma`, `zstd` | Crate phổ biến, tương thích Windows/Linux/macOS. `liblzma` (fork còn duy trì của `xz2`) và `zstd` biên dịch mã C đi kèm nên cần trình biên dịch C khi build |
| Không dùng 7z/RAR | Chưa có crate đủ tin cậy để đọc/ghi và test đầy đủ trong phạm vi này; tránh tuyên bố khống |
| Ghi tệp tạm + `persist`/`persist_noclobber` | Không bao giờ để lại tệp dở; `persist_noclobber` tránh ghi đè khi có đua; `rename` thay thế chính symlink thay vì đi theo nó |
| Đọc lại kiểm tra trước khi đổi tên (`verify`) | Không bao giờ lưu archive hỏng dưới tên đích; mặc định bật với TZIP |
| Giới hạn tính trên byte thực đọc ra | Header có thể nói dối (archive bomb) |
| Một crate lõi, hai giao diện | Bảo đảm CLI và GUI có cùng hành vi và giới hạn bảo mật |
| Ma trận kiểm thử trong lõi | Hành vi quan trọng (an toàn, hủy, xung đột) được kiểm chứng ở một nơi |

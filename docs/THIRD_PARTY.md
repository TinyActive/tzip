# Thư viện bên thứ ba

TZip phát hành theo giấy phép MIT. Bảng dưới liệt kê các phụ thuộc **trực tiếp** (phiên bản trong `Cargo.lock` / `package-lock.json` khi viết tài liệu). Danh sách đầy đủ gồm cả phụ thuộc gián tiếp có thể tạo bằng `cargo metadata` hoặc `cargo tree`, và `npm ls --all`.

## Rust

| Crate | Phiên bản | Giấy phép | Dùng để |
|---|---|---|---|
| zip | 9.9.0 | MIT | ZIP, AES-256 |
| tar | 0.4.x | MIT OR Apache-2.0 | TAR |
| flate2 | 1.1.x | MIT OR Apache-2.0 | gzip/deflate |
| bzip2 | 0.6.x | MIT OR Apache-2.0 | bzip2 |
| liblzma | 0.4.x | MIT OR Apache-2.0 (liblzma/XZ Utils: 0BSD / public domain) | xz |
| zstd | 0.14.x | BSD-3-Clause (libzstd: BSD-3-Clause) | zstd |
| blake3 | 1.8.9 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | checksum TZIP (khối, tệp, cấu trúc) |
| chacha20poly1305 | 0.11.0 | Apache-2.0 OR MIT | mã hóa AEAD của TZIP |
| argon2 | 0.6.0 | MIT OR Apache-2.0 | dẫn xuất khóa (Argon2id) cho TZIP |
| zeroize | 1.9.2 | Apache-2.0 OR MIT | xóa khóa khỏi bộ nhớ |
| getrandom | 0.4.3 | MIT OR Apache-2.0 | sinh salt/ID ngẫu nhiên cho TZIP |
| tempfile | 3.x | MIT OR Apache-2.0 | tệp tạm, đổi tên an toàn |
| glob | 0.3.x | MIT OR Apache-2.0 | khớp mẫu `--include` |
| time | 0.3.x | MIT OR Apache-2.0 | chuyển đổi thời gian ZIP |
| serde, serde_json | 1.x | MIT OR Apache-2.0 | báo cáo JSON, IPC |
| thiserror | 2.x | MIT OR Apache-2.0 | kiểu lỗi |
| clap | 4.x | MIT OR Apache-2.0 | CLI |
| ctrlc | 3.x | MIT OR Apache-2.0 | Ctrl+C |
| rpassword | 7.x | Apache-2.0 | nhập mật khẩu ẩn |
| tauri | 2.13 | Apache-2.0 OR MIT | vỏ ứng dụng desktop |
| tauri-plugin-dialog, tauri-plugin-opener | 2.x | Apache-2.0 OR MIT | hộp thoại chọn tệp, "hiện trong thư mục" |
| tauri-plugin-single-instance | 2.x | Apache-2.0 OR MIT | gom các lần gọi từ menu chuột phải vào một tiến trình |
| winreg (chỉ Windows) | 0.56 | MIT | ghi mục menu chuột phải vào registry |
| tauri-winres (build, chỉ Windows) | 0.3.x | MIT | nhúng icon vào `tzip.exe` |

Ứng dụng desktop trên Windows dùng Microsoft Edge WebView2 Runtime (cài riêng/hệ điều hành cung cấp theo điều khoản của Microsoft).

## JavaScript (giao diện)

| Gói | Giấy phép |
|---|---|
| react, react-dom | MIT |
| @tauri-apps/api, @tauri-apps/plugin-dialog, @tauri-apps/plugin-opener | Apache-2.0 OR MIT |
| vite, @vitejs/plugin-react, vitest | MIT |
| typescript | Apache-2.0 |
| eslint, typescript-eslint, eslint-plugin-react-hooks | MIT |
| @tauri-apps/cli | Apache-2.0 OR MIT |

Công cụ đóng gói NSIS (tải về bởi `tauri build` khi tạo trình cài đặt Windows) có giấy phép riêng (zlib/libpng-style).

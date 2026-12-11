# Bảo mật

## Mô hình đe dọa

Archive tải từ Internet là **dữ liệu không tin cậy**. Kẻ tấn công kiểm soát toàn bộ nội dung archive (tên mục, kích thước ghi trong header, loại mục, dữ liệu nén) và muốn: ghi tệp ra ngoài thư mục đích, ghi đè tệp của người dùng, làm đầy ổ đĩa/RAM/CPU, hoặc lừa ứng dụng thực thi nội dung.

Ngoài phạm vi: kẻ tấn công cục bộ có quyền ghi vào thư mục đích **trong lúc** đang giải nén (xem TOCTOU), phần mềm độc hại bên trong tệp giải nén (TZip không quét virus), lỗi trong các thư viện nén của bên thứ ba.

Mọi hành vi dưới đây nằm trong `archive-core` nên CLI và GUI giống nhau.

## Path traversal / Zip Slip

`safe_path::sanitize_entry_path` được áp cho **mọi** tên mục trước khi chạm vào đĩa. Bị từ chối trên mọi nền tảng:

- đường dẫn rỗng, chứa byte NUL;
- đường dẫn tuyệt đối (`/etc/x`), UNC (`\\server\share`, `//server/x`), tiền tố `\\?\`;
- tiền tố ổ đĩa (`C:\x`, `c:/x`, `C:x`);
- thành phần `..` ở bất kỳ vị trí nào (`a/../../x`, `..\x`);
- độ sâu vượt `max_depth` (mặc định 128).

Dấu `\` luôn được coi là dấu phân cách (khác biệt Windows/Unix không tạo lối thoát). Dấu `.` và thành phần rỗng bị bỏ.

Ở chế độ nghiêm ngặt kiểu Windows (`strict_windows_names`, **mặc định bật trên Windows**), còn từ chối: tên thiết bị (`CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `LPT0-9`, `CONIN$`, `CONOUT$`, kể cả khi có phần mở rộng như `nul.txt`), ký tự `: < > " | ? *` và ký tự điều khiển (chặn luôn alternate data stream `file:stream`), tên kết thúc bằng dấu chấm hoặc dấu cách.

Mục bị từ chối được báo trong `failed` với `kind = unsafe_path`; các mục còn lại vẫn được giải nén. `list` đánh dấu `unsafe_reason` và GUI hiển thị cảnh báo trước khi giải nén.

## Symlink và hard link

- **Không bao giờ tạo** symlink, hard link, tệp thiết bị hay tệp đặc biệt từ archive; chúng được báo là "đã bỏ qua".
- Khi tạo archive: không theo symlink/junction (kể cả khi nằm trong thư mục được chọn); chúng bị bỏ qua và liệt kê trong báo cáo.
- Khi giải nén, mỗi thành phần đường dẫn trong thư mục đích được kiểm tra bằng `symlink_metadata`; nếu đã tồn tại symlink (hoặc junction trên Windows) trên đường đi, mục đó bị từ chối. Thư mục được tạo từng cấp một (`create_dir`, không `create_dir_all`).
- Tệp được ghi qua tệp tạm rồi **đổi tên**: nếu đích đang là symlink thì chính symlink bị thay thế, dữ liệu không bao giờ ghi qua symlink ra ngoài.

## Ghi đè an toàn

- Chính sách mặc định khi tệp đã tồn tại: **bỏ qua** và báo cáo. Ghi đè/đổi tên chỉ khi người dùng chọn. "Hỏi" gọi callback; không có callback thì bỏ qua.
- Hai mục cùng đường dẫn trong một archive đi qua đúng cùng cơ chế xung đột (mục đầu thắng khi bỏ qua; đổi tên tạo `name (1)`, `name (2)`). Mục thư mục trùng tên tệp (và ngược lại) bị báo lỗi, không bị xóa.
- Tệp được tạo bằng tệp tạm trong chính thư mục đích rồi `persist_noclobber` (chống đua) hoặc `persist` (khi đã được phép ghi đè). Khi lỗi hoặc hủy, tệp tạm bị xóa.
- Tạo archive: ghi vào tệp tạm cạnh đích, kiểm tra (mặc định với TZIP, tùy chọn với định dạng khác: đọc lại toàn bộ tệp tạm), rồi đổi tên và đồng bộ thư mục chứa (Unix). Archive đích có sẵn không bị đụng tới nếu có lỗi/hủy; đã tồn tại mà không `overwrite` thì từ chối ngay. Tệp đầu ra nằm trong thư mục nguồn tự động bị loại khỏi danh sách nén.
- Không bao giờ tự mở hoặc thực thi tệp vừa giải nén. Không chạy lệnh nào lấy từ archive.
- Quyền Unix chỉ được khôi phục khi người dùng bật; luôn mask còn `0777` (bỏ setuid/setgid/sticky). Mặc định tệp có quyền `0644`.

## Archive bomb và giới hạn tài nguyên

`SafetyLimits` (giá trị mặc định, đều chỉnh được trong CLI `--max-*`, `--no-limits` và GUI "Giới hạn an toàn"):

| Giới hạn | Mặc định |
|---|---|
| Tổng dung lượng giải nén | 128 GiB |
| Dung lượng một mục | 64 GiB |
| Số mục | 500 000 |
| Độ sâu đường dẫn | 128 |
| Tỷ lệ giải nén tối đa (sau 256 MiB dữ liệu) | 1000 : 1 |

Cách thi hành:

- Số mục được kiểm tra trước khi giải nén (ZIP) hoặc theo từng mục (TAR).
- Kích thước khai báo trong header được kiểm tra sớm, nhưng giới hạn **thực sự** áp trên số byte đọc ra từ bộ giải nén, nên header nói dối vẫn bị chặn giữa chừng.
- Tỷ lệ nén: theo từng mục ZIP (dựa kích thước nén khai báo) và toàn cục dựa trên số byte nén đã tiêu thụ (TAR và luồng). Dữ liệu sau điểm kết thúc TAR (padding) cũng bị chặn ở 16 MiB.
- Vi phạm → dừng ngay với `limit_exceeded`, tệp đang ghi bị xóa; các tệp đã hoàn tất trước đó giữ nguyên. Không đệ quy vào archive lồng nhau.
- `list` và `test` cũng áp giới hạn (không treo trên archive bomb). Mặc định ngưỡng tỷ lệ 1000:1 có thể chặn dữ liệu cực kỳ dễ nén hợp lệ (ví dụ tệp toàn số 0 hàng GB nén bằng xz); khi đó thông báo lỗi nêu rõ cách nới giới hạn nếu tin tưởng archive.

## TZIP: dữ liệu không tin cậy

Tệp `.tzip` được xử lý như mọi archive khác: mọi tên mục đi qua `safe_path` và `Engine`, giới hạn `SafetyLimits` áp trên byte thực giải nén. Ngoài ra bộ đọc kiểm tra trước khi cấp phát: kích thước index (≤ 512 MiB), số mục/khối so với kích thước index, độ dài đường dẫn (≤ 32 KiB), bảng khối phải liên tục và phủ đúng vùng dữ liệu, mỗi khối được giải nén với trần `capacity = raw_len` (≤ 64 MiB) nên một khối không thể phình vượt khai báo. Kiểm thử: `malicious_paths_in_the_index_are_refused`, `inconsistent_indexes_are_rejected`, `every_region_of_the_archive_is_protected`.

## Liên kết tệp (chương trình mặc định)

Chỉ ghi vào `HKCU` (ProgID `TZip.Archive`, `Software\TZip`, `RegisteredApplications`), không cần quyền quản trị. TZip **không** cố vượt cơ chế bảo vệ `UserChoice` của Windows (không giả mạo hash lựa chọn của người dùng); loại tệp mà người dùng đã chọn chương trình khác chỉ được đổi qua trang Ứng dụng mặc định của Windows. Chương trình trước đó được lưu trong `Software\TZip\AssocBackup` và khôi phục khi bỏ liên kết. Tham số tệp truyền khi nhấn đúp được xử lý như mọi đường dẫn từ menu chuột phải (hành động `open`).

## Menu chuột phải

- Mục menu được ghi **chỉ cho người dùng hiện tại** (HKCU hoặc `~/.local/share`), không cần quyền quản trị, không thay đổi chương trình mặc định của loại tệp.
- Đường dẫn do trình quản lý tệp truyền vào là dữ liệu không tin cậy như mọi đầu vào khác: giải nén vẫn đi qua `archive-core` với đầy đủ kiểm tra đường dẫn, symlink, giới hạn và chính sách ghi đè. "Giải nén tại đây" dùng chính sách **hỏi** khi trùng tệp, không ghi đè im lặng.
- Hành động chỉ nhận danh sách cố định (`open`, `compress`, ...); `--format` chỉ chấp nhận định dạng nhiều tệp; đường dẫn không tồn tại bị loại. Lệnh đăng ký trong registry luôn đặt đường dẫn ứng dụng trong dấu nháy kép và đường dẫn tệp đứng sau `--`.
- Mục menu trỏ tới đường dẫn tuyệt đối của `tzip-desktop`; nếu di chuyển hoặc xóa thủ công ứng dụng mà chưa gỡ, các mục sẽ trỏ vào tệp không còn (không gây hại, chỉ báo lỗi khi bấm). Trình gỡ NSIS tự gỡ các mục; bản portable cần bấm **Gỡ bỏ** (hoặc `tzip shell uninstall`) trước khi xóa.

## Mật khẩu và mã hóa

- ZIP AES-256 (qua crate `zip`) và TZIP (Argon2id + XChaCha20-Poly1305, xem [TZIP.md](TZIP.md)). TZip không tự viết thuật toán mã hóa.
- Mật khẩu: kiểu `Secret` (Debug in `Secret(***)`, không `Serialize`, trường `password` bị bỏ khi serialize tùy chọn). CLI không nhận mật khẩu từ tham số dòng lệnh (lộ qua danh sách tiến trình) mà qua nhắc ẩn hoặc biến môi trường. Mật khẩu không được ghi log hay đưa vào thông báo lỗi.
- Sai mật khẩu cho thông báo rõ ràng, không crash; GUI cho nhập lại.
- AES của ZIP được xác thực bằng HMAC khi đọc hết dữ liệu mục; ZipCrypto không có xác thực nên TZip không tạo định dạng này.
- TZIP mã hóa từng khối và index (nên giấu cả tên tệp) bằng AEAD; nonce duy nhất theo số thứ tự khối, AAD gắn khối với header, vị trí và kích thước nên không thể tráo/đảo/cắt mà không bị phát hiện (kiểm thử `encrypted_archives_detect_tampering_and_reordering`). Tham số Argon2id đọc từ tệp bị giới hạn (≤ 256 MiB, ≤ 8 lượt, ≤ 8 luồng; bản ghi luôn dùng 19 MiB, 2 lượt, 1 luồng) để tệp độc hại không thể buộc tiêu tốn tài nguyên tùy ý. Không có khóa nào được lưu; mất mật khẩu là mất dữ liệu.

## Thực thi mã ngoài ý muốn (kết quả rà soát)

- Không có `Command::new`/`ShellExecute` nào nhận dữ liệu từ archive; lệnh duy nhất được khởi chạy là `explorer.exe ms-settings:...` (đường dẫn tuyệt đối trong `%SystemRoot%`).
- Cờ bảo trì của `tzip-desktop` (`--cli-register`, `--cli-unregister`, `--shell-uninstall`) chỉ có hiệu lực khi đứng đầu danh sách đối số; tên tệp truyền sau `--` không bao giờ kích hoạt chúng (`maintenance_flags_only_count_as_the_first_argument`).
- Menu chuột phải trên Linux: đường dẫn ứng dụng được quote cho shell (`'...'`) trong script Nautilus và cho Desktop Entry (`"..."`, escape `\`, `$`, backtick, `%`) trong Dolphin/Nemo; đường dẫn có ký tự điều khiển bị từ chối; tệp được ghi qua tệp tạm rồi đổi tên nên symlink có sẵn bị thay thế thay vì ghi xuyên (`hostile_application_paths_cannot_inject_commands`, `installing_replaces_symlinks_instead_of_writing_through_them`).
- Junction/reparse point có sẵn trong thư mục đích bị từ chối như symlink (`preexisting_junctions_in_destination_are_not_followed`, Windows); các tên kiểu WinRAR (`a.pdf /x.cmd`, ADS, `$I30`, `\\.\`) bị chặn (`windows_name_tricks_are_rejected_in_strict_mode`).
- CLI lọc ký tự điều khiển và bidi trong tên mục/thông báo trước khi in (`terminal_escapes_in_names_are_neutralised`).
- TZIP: số luồng giải nén bị giảm theo kích thước khối để bộ nhớ trong bay không vượt khoảng 2 GiB dù header khai báo khối 64 MiB (`hostile_block_sizes_cannot_multiply_memory_use`); tham số Argon2id bị chặn (`key_derivation_parameters_from_the_file_are_bounded`).
- `tests/malformed.rs` đột biến ngẫu nhiên có hạt giống cố định các archive ZIP, ZIP mã hóa, TZIP, TZIP mã hóa và họ TAR (list/test/extract): không panic và không tạo tệp ngoài thư mục đích.
- Chuỗi cung ứng: `cargo audit` không có lỗ hổng (chỉ cảnh báo "unmaintained" của phụ thuộc gián tiếp của Tauri), `npm audit --omit=dev` sạch; CI chạy lại cả hai, ghim action theo SHA và dùng `GITHUB_TOKEN` quyền tối thiểu.
- Chưa làm (rủi ro còn lại): TOCTOU thư mục đích (xem dưới), Mark-of-the-Web/quarantine không được chép sang tệp giải nén, bản phát hành chưa ký mã, chưa có fuzzing liên tục (libFuzzer không dùng được trên toolchain Windows hiện tại).

## Quyền riêng tư

Không telemetry, không tự cập nhật, không kết nối mạng; không có mã gọi mạng trong repo. Ứng dụng desktop chỉ xin quyền hộp thoại chọn tệp và "hiện trong thư mục". CSP của webview: `default-src 'self'`, không tải tài nguyên ngoài. Không cần quyền admin/root.

## TOCTOU và giới hạn còn lại

- Kiểm tra symlink trên đường dẫn đích diễn ra ngay trước khi tạo/ghi; kẻ tấn công cục bộ có thể thay một thư mục trong cây đích bằng symlink **giữa** hai bước đó. TZip giảm thiểu bằng ghi qua tệp tạm + đổi tên (không bao giờ mở tệp đích có sẵn để ghi) nhưng không dùng `openat`/`O_NOFOLLOW` theo từng thư mục. Đừng giải nén vào thư mục mà tài khoản không tin cậy có thể ghi.
- Tên tệp trong ZIP có thể mã hóa bằng CP437 hoặc UTF-8 (cờ EFS); TZip dùng cách giải mã của crate `zip`.
- Trên Windows, đường dẫn dài hơn `MAX_PATH` có thể thất bại nếu hệ thống chưa bật long path.
- Thời gian sửa đổi: giá trị 1980–2107 của ZIP và timestamp TAR 64-bit được áp dụng nguyên văn khi bật "khôi phục thời gian".

## Kiểm thử bảo mật

`crates/archive-core/tests/security.rs` và `safe_path` unit test chứng minh: không thể ghi ra ngoài thư mục đích bằng `../`, đường dẫn tuyệt đối Unix/Windows, UNC, tên thiết bị Windows, ADS, ký tự lạ, symlink trỏ ra ngoài (trong archive) hay symlink có sẵn trong thư mục đích (Unix); trùng mục, xung đột tệp/thư mục, giới hạn số mục/dung lượng/tỷ lệ nén/độ sâu và header nói dối đều được xử lý như mô tả ở trên.

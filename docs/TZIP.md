# Định dạng TZIP (`.tzip`)

TZIP là container riêng của TZip, thiết kế cho hai mục tiêu: **nén/giải nén song song theo mặc định** và **phát hiện chính xác dữ liệu hỏng**. Công cụ ngoài (7-Zip, WinRAR...) không mở được; chỉ TZip (GUI/CLI/`archive-core`) đọc và ghi định dạng này. Phiên bản đặc tả: **1.0**.

Mã nguồn: `crates/archive-core/src/tzip/` (`spec.rs` bố cục nhị phân, `crypto.rs`, `writer.rs`, `reader.rs`). Bài kiểm tra `hand_made_archive_follows_the_documented_layout` (`crates/archive-core/tests/tzip.rs`) dựng một tệp TZIP bằng một bản cài đặt độc lập theo đúng mô tả dưới đây để bảo đảm tài liệu và mã khớp nhau.

## Ý tưởng

- Nội dung của **mọi tệp được nối liền** thành một luồng logic, rồi cắt thành các **khối** cùng kích thước (khối cuối có thể ngắn hơn). Mỗi khối là một đơn vị nén **độc lập** (một frame zstd), nên nhiều khối được nén hoặc giải nén cùng lúc trên nhiều luồng CPU. Tệp nhỏ dùng chung khối (tỷ lệ nén tốt, ít overhead); tệp lớn trải trên nhiều khối (nén song song được cả một tệp duy nhất).
- Danh mục (index) nằm ở cuối tệp nên ghi tuần tự không cần `seek` và liệt kê tức thời mà không đọc dữ liệu.
- Mọi cấu trúc đều có checksum BLAKE3 nên lỗi được định vị đến từng khối/tệp, và hỏng ở một khối chỉ làm hỏng các tệp nằm trên khối đó.

## Bố cục

Mọi số nguyên là little-endian. `H16(x)` là 16 byte đầu của BLAKE3-256 của `x`.

```text
[Header 108][Block 0][Block 1]...[Block N-1][Index][Index (bản sao giống hệt)][Footer 96]
```

### Header (108 byte)

| Offset | Độ dài | Trường |
|---:|---:|---|
| 0 | 8 | magic `89 54 5A 49 50 0D 0A 1A` (`\x89TZIP\r\n\x1a`, phát hiện hỏng do chuyển chế độ text) |
| 8 | 1 | phiên bản chính (1); đọc từ chối phiên bản chính khác |
| 9 | 1 | phiên bản phụ (0) |
| 10 | 2 | cờ: bit 0 = mã hóa; các bit khác phải bằng 0 |
| 12 | 1 | codec: 0 = lưu nguyên (mọi khối store), 1 = zstd |
| 13 | 1 | mức zstd đã dùng (thông tin) |
| 14 | 1 | `log2` kích thước khối, từ 16 (64 KiB) đến 26 (64 MiB) |
| 15 | 1 | dành riêng (0) |
| 16 | 16 | `file_id`: ngẫu nhiên khi mã hóa; toàn 0 khi không mã hóa (để kết quả xác định) |
| 32 | 16 | salt Argon2id (0 khi không mã hóa) |
| 48 | 4 | `m_cost` (KiB), 4 byte `t_cost`, 4 byte `p_cost` (0 khi không mã hóa) |
| 60 | 32 | `key_check` (AEAD của hằng số, để phân biệt sai mật khẩu với dữ liệu hỏng; 0 khi không mã hóa) |
| 92 | 16 | `H16` của 92 byte đầu |

### Khối

Mỗi khối là tiêu đề 32 byte rồi `payload`:

| Offset | Độ dài | Trường |
|---:|---:|---|
| 0 | 4 | `54 42 4B 01` (đánh dấu đồng bộ) |
| 4 | 1 | cờ: bit 0 = payload là dữ liệu gốc (store), bit 1 = đã mã hóa |
| 5 | 3 | dành riêng (0, đọc từ chối nếu khác 0) |
| 8 | 4 | `raw_len` |
| 12 | 4 | `payload_len` |
| 16 | 16 | `H16` của dữ liệu gốc; **0 khi mã hóa** (không lộ hash của nội dung gốc, AEAD đã xác thực) |

Khối là frame zstd có bật checksum nội dung, hoặc dữ liệu gốc nếu nén cho kết quả từ 95% kích thước gốc trở lên. Mọi khối có `raw_len` đúng bằng kích thước khối, trừ khối cuối (1..=kích thước khối). Nếu mã hóa, payload là `ciphertext || tag` (tag 16 byte).

### Index

Được ghi hai lần liên tiếp, giống hệt nhau. Nội dung (trước khi nén/mã hóa):

```text
u64 số mục, u64 số khối
mỗi mục : u8 loại (0 tệp, 1 thư mục) | u32 độ dài đường dẫn | đường dẫn UTF-8 (dấu '/', tối đa 32 KiB)
          | u64 size | i64 mtime (giây Unix UTC, i64::MIN = không có) | u32 mode (0xFFFFFFFF = không có)
          | u64 offset logic | 32 byte BLAKE3-256 của nội dung tệp (0 với thư mục)
mỗi khối: u64 offset vật lý | u32 payload_len | u32 raw_len
```

Các mục theo đúng thứ tự luồng logic: `offset` của mục đầu là 0 và mỗi mục bắt đầu ngay sau mục trước; tổng `size` bằng tổng `raw_len` của các khối. Bảng khối phải liên tục từ cuối header đến đầu index. Đọc từ chối mọi index vi phạm các ràng buộc này, kể cả số mục/khối lớn hơn kích thước index.

Dạng lưu trên đĩa của mỗi bản sao: zstd (mức 3) của nội dung trên (không nén nếu codec = 0), rồi mã hóa AEAD nếu có mật khẩu. Index đã giải nén tối đa 512 MiB.

### Footer (96 byte)

| Offset | Độ dài | Trường |
|---:|---:|---|
| 0 | 8 | offset bản index thứ nhất |
| 8 | 8 | độ dài một bản index trên đĩa |
| 16 | 8 | offset bản index thứ hai (= offset thứ nhất + độ dài) |
| 24 | 8 | độ dài index sau khi giải nén |
| 32 | 16 | `H16` của dữ liệu index trên đĩa (sau mã hóa nếu có) |
| 48 | 8 | tổng byte gốc |
| 56 | 8 | số khối |
| 64 | 8 | số mục |
| 72 | 16 | `H16` của 72 byte đầu footer |
| 88 | 8 | `TZIPEND\0` |

Đọc: lấy 96 byte cuối, kiểm tra magic kết và hash, kiểm tra các offset khớp kích thước tệp (tệp bị cắt cụt bị phát hiện ngay ở bước này), đọc bản index thứ nhất, nếu hash sai thì dùng bản thứ hai.

## Mã hóa

- Khóa 32 byte = **Argon2id** (phiên bản 0x13) từ mật khẩu UTF-8 và salt trong header. Tham số khi ghi: 19 MiB bộ nhớ, 2 lượt, 1 luồng. Khi đọc chấp nhận tới 256 MiB, 8 lượt, 8 luồng; ngoài khoảng này bị từ chối.
- **XChaCha20-Poly1305** cho từng khối và cho index. Nonce 24 byte = `file_id` (16 byte) + bộ đếm u64: số thứ tự khối cho khối; hằng số riêng cho index và `key_check`.
- AAD gắn dữ liệu với đúng tệp và đúng vị trí: `H16(60 byte đầu header)` + nhãn miền (`B`/`I`/`K`) và, với khối, số thứ tự khối + `raw_len` + cờ. Vì vậy tráo, đảo thứ tự hay chép khối giữa các tệp đều làm xác thực thất bại.
- Tên tệp nằm trong index nên **cũng được mã hóa**: cần mật khẩu để liệt kê (`list_archive` nhận mật khẩu; CLI `tzip list --password`; GUI hỏi khi mở).
- Sai mật khẩu → `invalid_password` (qua `key_check`), không có mật khẩu → `password_required`, dữ liệu bị sửa → `corrupt`.
- Mã hóa không tự cài thuật toán: dùng các crate `argon2`, `chacha20poly1305`, `zeroize` (xem [THIRD_PARTY.md](THIRD_PARTY.md)). Khóa được `zeroize` khi giải phóng. Archive mã hóa không xác định (salt và `file_id` ngẫu nhiên).

## Song song và bộ nhớ

- **Nén**: luồng gọi đọc nguồn qua `Tracker::copy`, tính BLAKE3 theo tệp và cắt khối; `N` luồng công nhân hash/nén/mã hóa khối; một luồng ghi theo đúng thứ tự khối. Kết quả **không phụ thuộc số luồng** (kiểm thử `output_does_not_depend_on_thread_count`) trừ khi mã hóa.
- **Giải nén/kiểm tra**: một luồng đọc các khối cần thiết (bỏ qua khối của mục không được chọn), `N` luồng công nhân kiểm tra hash/AEAD và giải nén, kết quả được trả theo thứ tự cho `Engine` (cùng `safe_path`, `SafetyLimits`, xung đột, tệp tạm như mọi định dạng khác). Hash BLAKE3 của từng tệp được kiểm tra khi đọc hết tệp.
- Số luồng mặc định = số lõi CPU (tối đa 64), tự giảm khi bộ nhớ ước tính vượt ~1,5 GiB (zstd mức cao tốn nhiều bộ nhớ hơn) và không vượt quá số khối. `--threads` ghi đè.
- Bộ nhớ chặn trên xấp xỉ vài lần `N × kích thước khối`: các hàng đợi giữa các luồng có giới hạn.
- Mức nén: Fast = zstd 1, Normal = zstd 3, High = zstd 12, Maximum = zstd 19, Store = không nén. Khối mặc định 4 MiB cho Fast/Normal. High và Maximum chọn khối theo tổng dung lượng nguồn (chỉ phụ thuộc mức và dữ liệu, không phụ thuộc máy): khoảng 1/8 tổng dung lượng, làm tròn xuống lũy thừa của 2, trong khoảng 4-32 MiB (Maximum: 8-32 MiB). Đổi bằng `--block-size`. Khối lớn nén tốt hơn nhưng cho ít song song hơn và tốn RAM hơn.
- Từ mức zstd 7 trở lên (High, Maximum), mỗi khối được thăm dò bằng zstd mức 1 trước: nếu gần như không nén được (từ 95% kích thước gốc) thì lưu nguyên và bỏ qua lần nén chậm. Khi khối từ 16 MiB trở lên, zstd bật long distance matching để tìm lặp lại xa trong cùng khối. Cả hai chỉ ảnh hưởng phía ghi: frame zstd vẫn chuẩn, cửa sổ không vượt kích thước khối (tối đa 32 MiB khi tự chọn), nên định dạng và trình đọc không đổi.

## Số đo tham khảo

Một lần đo trên máy phát triển (Windows 11, 4 luồng logic, SSD, bản `--release`, dữ liệu tổng hợp 255 MB: 600 tệp văn bản 250 KB + 3000 tệp 4 KB + 100 MB ngẫu nhiên). Đây **không phải cam kết hiệu năng**; kết quả phụ thuộc CPU, đĩa và dữ liệu.

| Thao tác | Thời gian | Kích thước |
|---|---:|---:|
| `tzip` Normal, 1 luồng, có kiểm tra sau ghi | 2,30 s | 153,1 MB |
| `tzip` Normal, 4 luồng, có kiểm tra sau ghi | 1,31 s | 153,1 MB |
| `tzip` Normal, 4 luồng, `--no-verify` | 1,11 s | 153,1 MB |
| `tzip` Maximum (zstd 19), 4 luồng, `--no-verify` | 38,8 s | 146,9 MB |
| `tar.zst` Normal (tuần tự) | 2,29 s | 153,1 MB |
| `zip` Normal (tuần tự) | 5,87 s | 164,0 MB |
| `tzip test`, 1 luồng / 4 luồng | 0,47 s / 0,27 s | |

Nén song song nhanh khoảng 1,75× (có kiểm tra) đến 2,1× (không kiểm tra) so với một luồng trên máy 4 luồng logic; một luồng cho kích thước và tốc độ gần bằng `tar.zst`. Giải nén cả 3600 tệp ra đĩa trong lần đo này bị giới hạn bởi việc ghi tệp (5–7 s cho mọi định dạng) nên không cho thấy lợi ích song song; lợi ích rõ hơn với ít tệp lớn và với `test`.

### Mức High, Maximum và khối lớn

Đo bằng `scripts/bench-tzip.ps1` (trung vị 3 lần, riêng Maximum 1 lần), Intel i3-8100 4 lõi, 32 GB RAM, Windows, bản build MinGW (`--release`), `--no-verify`, máy không chạy tác vụ khác (độ nhiễu thời gian vài chục phần trăm khi máy bận). Dữ liệu: một tệp nhật ký văn bản ASCII 375.302.785 byte (dòng ngắn ~55 byte, nhiều tên miền lặp lại). Đây **không phải cam kết hiệu năng**.

| Mức | Trước: thời gian / dung lượng | Sau: thời gian / dung lượng |
|---|---:|---:|
| Fast | 0,89 s / 190.537.843 (50,77%) | không đổi (cùng thuật toán) |
| Normal | 1,62 s / 173.077.889 (46,12%) | 1,58 s / 173.077.889 (46,12%) |
| High (mới) | không có | 17,3 s / 139.820.063 (37,26%) |
| Maximum | 79,3 s / 141.765.946 (37,77%) | 101,6 s / 132.621.562 (35,34%) |

High đạt dung lượng ngang Maximum cũ trong khoảng 1/5 thời gian. Maximum mới nhỏ hơn 6,4% với thời gian tăng khoảng 28% và RAM đỉnh 448 -> 799 MB. Giải nén/kiểm tra không chậm đi đáng kể (`test` 0,60-0,65 s, `extract` 0,65-0,71 s cho cả ba). Tăng khối ở mức Normal gần như vô ích (4 MiB -> 64 MiB chỉ giảm 0,4%), nên Fast/Normal giữ khối 4 MiB.

Bộ dữ liệu hỗn hợp (40 MiB nhật ký + 100 MiB dữ liệu ngẫu nhiên): Maximum 16,6 s -> 12,7 s và 119.178.226 -> 118.520.138 byte nhờ thăm dò khối không nén được; High 2,1 s / 119.295.207 byte.

## Toàn vẹn dữ liệu

| Lớp | Phát hiện |
|---|---|
| Header, footer, mỗi bản index | BLAKE3-128 (hỏng một bản index vẫn đọc được bản kia) |
| Mỗi khối | frame zstd có checksum + BLAKE3-128 của dữ liệu gốc (hoặc tag AEAD khi mã hóa) |
| Mỗi tệp | BLAKE3-256 trên toàn bộ nội dung tệp, kiểm tra khi giải nén/kiểm tra |
| Tệp bị cắt cụt | footer không khớp kích thước tệp |
| Sau khi tạo | `create` đọc lại và kiểm tra toàn bộ archive trên tệp tạm **trước khi** đổi tên thành tệp đích (mặc định bật cho tzip, tắt bằng `--no-verify`/`verify: false`) |

Một byte hỏng ở bất kỳ vị trí nào của tệp (ngoài bản index thứ hai khi bản thứ nhất còn nguyên) đều bị phát hiện; xem `random_single_byte_damage_is_never_silent`.

Khi giải nén, khối hỏng làm các tệp nằm trên khối đó vào danh sách `failed` (không để lại tệp dở) còn các tệp khác vẫn được giải nén.

## Giới hạn của phiên bản 1.0

- Nếu footer hỏng hoặc cả hai bản index hỏng thì archive không đọc được (đọc báo `corrupt`); chưa có chế độ "salvage" quét các khối để dựng lại. Đánh dấu đồng bộ trong tiêu đề khối và checksum trong từng khối đã chừa chỗ cho việc này.
- Chưa có bản ghi khôi phục (Reed-Solomon) để tự sửa dữ liệu hỏng; chỉ phát hiện.
- Không lưu symlink/hard link/tệp đặc biệt (giống ZIP/TAR của TZip); mtime độ phân giải giây; quyền Unix chỉ lưu `mode` như ZIP.
- Kích thước ước lượng "đã nén" của từng mục trong danh sách là phần tỷ lệ của các khối mà mục chiếm (các mục dùng chung khối), không phải con số chính xác.
- Chưa chia volume.

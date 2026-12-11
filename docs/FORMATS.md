# Định dạng được hỗ trợ

Mọi dòng "Có" dưới đây (và mục [Archive nhiều phần](#archive-nhiều-phần-multi-volume)) đều có test tạo/đọc thực tế trong `crates/archive-core/tests` (và `crates/archive-cli/tests`).

## Ma trận

| Định dạng | Phần mở rộng nhận diện | Tạo | Liệt kê | Giải nén | Kiểm tra | Thuật toán | Mã hóa |
|---|---|:-:|:-:|:-:|:-:|---|---|
| ZIP | `.zip` | Có | Có | Có | Có | Store, Deflate (đọc thêm Bzip2, Zstd) | AES-256 (tạo + giải mã) |
| TZIP | `.tzip` | Có | Có | Có | Có | Store, zstd theo khối độc lập (song song) | XChaCha20-Poly1305 + Argon2id (mã hóa cả tên tệp) |
| TAR | `.tar` | Có | Có | Có | Có | không nén | Không |
| TAR.GZ | `.tar.gz`, `.tgz` | Có | Có | Có | Có | gzip | Không |
| TAR.BZ2 | `.tar.bz2`, `.tbz2`, `.tbz` | Có | Có | Có | Có | bzip2 | Không |
| TAR.XZ | `.tar.xz`, `.txz` | Có | Có | Có | Có | xz (LZMA2) | Không |
| TAR.ZST | `.tar.zst`, `.tzst` | Có | Có | Có | Có | zstd | Không |
| GZ | `.gz` | Có | Có | Có | Có | gzip | Không |
| BZ2 | `.bz2` | Có | Có | Có | Có | bzip2 | Không |
| XZ | `.xz` | Có | Có | Có | Có | xz | Không |
| ZST | `.zst` | Có | Có | Có | Có | zstd | Không |

Nhận diện **dựa trên nội dung** (magic number): `89 54 5A 49 50 0D 0A 1A` (TZIP), `PK\x03\x04`/`PK\x05\x06` (ZIP), `1F 8B` (gzip), `BZh1`-`BZh9` (bzip2), `FD 37 7A 58 5A 00` (xz), `28 B5 2F FD` (zstd), và `ustar` hoặc checksum hợp lệ của header TAR. Với luồng nén, TZip giải nén 512 byte đầu để biết bên trong có phải TAR hay không. Tệp đổi sai phần mở rộng vẫn được nhận đúng; tệp không phải archive trả `UnknownFormat`.

Định dạng một tệp (GZ/BZ2/XZ/ZST) **không phải archive nhiều tệp**: `create` từ chối, dùng `compress`/`decompress`. Tên đầu ra mặc định: `compress` thêm đuôi (`report.log` → `report.log.gz`); `decompress` bỏ đuôi (`report.log.gz` → `report.log`, `a.tgz` → `a.tar`); tên không nhận ra được thành `<tên>.decompressed`. TZip không bao giờ ghi đè nguồn hoặc đích có sẵn khi không có `--overwrite`.

## Mức nén

| Mức | ZIP | TZIP | TAR | gzip / bzip2 / xz | zstd |
|---|---|---|---|---|---|
| Store | Store | Store (không nén) | không nén | không hỗ trợ | không hỗ trợ |
| Fast | Deflate 1 | zstd 1 | — | 1 | 1 |
| Normal (mặc định) | Deflate 6 | zstd 3 | — | 6 | 3 |
| High | Deflate 8 | zstd 12 | — | 8 | 12 |
| Maximum | Deflate 9 | zstd 19 | — | 9 | 19 |

Chọn "Store" với định dạng không hỗ trợ trả lỗi rõ ràng (CLI/GUI) thay vì âm thầm đổi mức. Số mức không so sánh được giữa các thuật toán. Mức zstd tối đa là 19 (không dùng chế độ ultra 20–22 vì tốn bộ nhớ lớn).

## Mã hóa

- **ZIP và TZIP** có mật khẩu. ZIP dùng **AES-256** (WinZip AE-2), tên tệp vẫn đọc được. TZIP dùng XChaCha20-Poly1305 với khóa Argon2id và mã hóa cả tên tệp (xem [TZIP.md](TZIP.md)).
- ZIP dùng ZipCrypto (cũ, yếu) có thể được thư viện `zip` giải mã nhưng TZip chưa có test cho trường hợp này và **không tạo** ZipCrypto.
- Mật khẩu sai → `invalid_password`; thiếu mật khẩu → `password_required`; không bao giờ xuất hiện trong log hay thông báo lỗi.
- TAR và các luồng nén không hỗ trợ mật khẩu: yêu cầu có mật khẩu cho các định dạng này bị từ chối (`unsupported`).
- TZip không tự cài đặt thuật toán mã hóa; ZIP dùng `aes`, `hmac`, `pbkdf2`, `sha1` qua crate `zip`; TZIP dùng `argon2` và `chacha20poly1305`.

## Hành vi theo định dạng

- **TZIP**: danh mục ở cuối tệp nên liệt kê tức thời; nén và giải nén song song theo khối; BLAKE3 theo khối và theo tệp, đọc lại kiểm tra trước khi lưu; khối hỏng chỉ làm hỏng các tệp nằm trên khối đó. Đặc tả đầy đủ: [TZIP.md](TZIP.md).
- **ZIP**: đọc danh mục ở cuối tệp nên liệt kê tức thời; CRC được kiểm tra khi đọc hết dữ liệu từng mục, mục sai CRC được báo riêng và không để lại tệp. ZIP64 được hỗ trợ (tệp ≥ 2 GiB tạo với ZIP64). Thời gian sửa đổi lưu theo UTC.
- **TAR\***: đọc tuần tự; liệt kê/kiểm tra cần giải nén toàn bộ luồng (không có danh mục). Tên dài dùng phần mở rộng GNU/PAX. Tạo archive ghi uid/gid = 0 và không lưu tên người dùng. Hard link, symlink, tệp sparse và tệp thiết bị bị báo là "đã bỏ qua" khi giải nén.
- **Luồng đơn**: hỗ trợ nhiều member nối tiếp (gzip/bzip2/xz); CRC/checksum của luồng được kiểm tra. Tệp zstd do TZip tạo có checksum nội dung (bật từ phiên bản này); tệp `.zst`/`.tar.zst` tạo bởi bản cũ hơn hoặc công cụ khác có thể không có checksum, khi đó hỏng dữ liệu bên trong có thể không bị `test` phát hiện.
- **TAR không có checksum cho dữ liệu**: `.tar` thuần không phát hiện được hỏng trong thân tệp; hãy dùng `.tzip`, `.zip` hoặc codec có checksum khi cần phát hiện lỗi.

## Archive nhiều phần (multi-volume)

`create --volume-size <SIZE>` (CLI) hoặc mục **Chia thành nhiều phần** (giao diện) cắt archive thành các tệp có dung lượng tối đa `SIZE` (tối thiểu 64 KiB, tối đa 65 534 phần). Hai kiểu đặt tên, chọn bằng `--volume-style`:

| Kiểu | Tên tệp | Áp dụng cho | Tương thích |
|---|---|---|---|
| `numbered` (mặc định) | `name.ext.001`, `.002`, … (đủ 3 chữ số, thành 4 chữ số từ phần 1000) | mọi định dạng tạo được (zip, tzip, tar, tar.gz, tar.bz2, tar.xz, tar.zst) | 7-Zip (`-v`), WinRAR, HJSplit, `split`/`cat`: nối các phần theo thứ tự ra đúng archive gốc |
| `zip` | `name.z01`, `name.z02`, …, `name.zip` (đĩa cuối) | chỉ ZIP | ZIP chia theo APPNOTE 8.5 (WinZip, 7-Zip, WinRAR): dấu `PK\x07\x08` ở đầu đĩa 1, số đĩa trong danh mục trung tâm, không cắt ngang header |

- **Đọc**: `list`, `test`, `extract` (và giao diện) nhận **phần bất kỳ** của bộ, tự tìm các phần còn lại cùng thư mục (không phân biệt hoa/thường của hậu tố); chỉ cần các phần nằm chung thư mục. Thiếu phần giữa chừng hoặc phần đầu báo lỗi `missing_volume` kèm tên tệp thiếu; thiếu phần cuối của kiểu `numbered` làm archive bị cắt cụt nên báo `corrupt`. Với `.zip` (đĩa cuối), TZip chỉ coi là bộ nhiều đĩa khi cạnh nó có `.z01` và bản ghi cuối cho biết đây không phải đĩa 0.
- **Ghi**: archive được tạo (và kiểm tra lại nếu bật `verify`) thành một tệp tạm rồi mới cắt, mỗi phần ghi ra tệp tạm trong thư mục đích và cả bộ chỉ được đổi tên vào chỗ khi đã đủ. Hủy hoặc lỗi giữa chừng không để lại phần nào; vì vậy cần dư dung lượng khoảng gấp đôi archive trong lúc tạo. Không ghi đè bộ có sẵn nếu thiếu `--overwrite`; khi ghi đè, các phần thừa của bộ cũ lớn hơn được xóa sau khi bộ mới đã vào chỗ. Chính các phần đầu ra không bao giờ bị nén vào archive.
- ZIP kiểu `zip` có thể ngắn hơn cỡ yêu cầu ở một số đĩa vì không cắt ngang header; nếu cả archive vừa một đĩa thì tạo `.zip` thường (không có dấu `PK\x07\x08`). Kiểu `numbered` luôn tạo `.001` ngay cả khi chỉ có một phần (như 7-Zip).
- Mở bộ ZIP nhiều đĩa không sao chép dữ liệu: TZip dựng danh mục trung tâm trong bộ nhớ (giới hạn 512 MiB) với offset tuyệt đối trên luồng nối các đĩa và kiểm tra mọi số đĩa/offset theo kích thước tệp thật.
- Không đăng ký `.001`/`.z01` làm đuôi mặc định của TZip (đuôi dùng chung với công cụ khác); mở bằng nút **Mở archive**, kéo thả, menu chuột phải hoặc dòng lệnh.
- Kiểm thử chéo trên Windows với 7-Zip 24.09 và WinRAR 7.1 (`scripts/interop-volumes.ps1`, chạy tay, không nằm trong CI): 7-Zip kiểm tra/giải nén bộ `.001` (zip, tar.gz, tar.zst) và bộ `.z01`/`.zip` do TZip tạo; WinRAR giải nén bộ `.zip.001` và bộ `.zip` nhiều đĩa (mở bằng tệp `.zip`; mở bằng `.z01` thì WinRAR báo lỗi); TZip đọc bộ `.zip.001` và `.tar.gz.001` do 7-Zip tạo. Chưa thử với tệp do WinZip hay Info-ZIP tạo. RAR/7z volume (`.part1.rar`, `.r00`, `.7z.001`) không thuộc phạm vi vì TZip chưa hỗ trợ 7Z/RAR.
## Chưa hỗ trợ

7Z, RAR (kể cả volume `.part1.rar`, `.r00`, `.7z.001` của chúng), khôi phục dữ liệu hỏng (Reed-Solomon), tạo/giải nén ZIP bằng phương thức LZMA/PPMd/WavPack, mã hóa cho TAR, khôi phục symlink/hard link, tệp TAR sparse.

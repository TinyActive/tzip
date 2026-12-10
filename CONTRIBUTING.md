# Đóng góp và quy trình phát hành

## Quy trình nhánh và commit

1. Không commit thẳng vào `main`. Tạo nhánh ngắn hạn từ `main`:

   ```bash
   git switch main && git pull --ff-only
   git switch -c feat/ten-ngan-gon
   ```

   Tên nhánh: `<type>/<slug>` với type là `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`; slug chữ thường, nối bằng gạch ngang (`fix/zip64-reader`, `ci/release-pages`).

2. Cài hook kiểm tra thông điệp commit (một lần mỗi bản clone): `bash scripts/setup-hooks.sh`.

3. Commit theo [Conventional Commits](https://www.conventionalcommits.org/):

   ```text
   <type>(<scope>)?: <mô tả ngắn, thể mệnh lệnh, không dấu chấm cuối>
   ```

   - `type`: `feat`, `fix`, `perf`, `refactor`, `docs`, `style`, `test`, `build`, `ci`, `chore`, `revert`.
   - `scope` (tùy chọn): `core`, `cli`, `desktop`, `ui`, `shell`, `ci`, `docs`.
   - Thay đổi phá vỡ tương thích: `feat(core)!: ...` hoặc footer `BREAKING CHANGE: ...`.
   - Kiểm tra nhanh: `bash scripts/check-commit-message.sh "feat(ui): thêm hộp thoại"`.

4. Chạy các lệnh kiểm tra trong [AGENTS.md](AGENTS.md), rồi push và mở PR:

   ```bash
   git push -u origin feat/ten-ngan-gon
   gh pr create --title "feat(ui): thêm hộp thoại" --body "..."
   ```

5. **Tiêu đề PR phải đúng chuẩn** (CI `Commit lint` kiểm tra). Merge bằng **Squash and merge**; tiêu đề PR trở thành commit trên `main`.

## Version và phát hành tự động

Version không được sửa trong code. Nguồn sự thật là git tag `vX.Y.Z`; workflow `Release` tính version kế tiếp mỗi khi có commit mới trên `main` (sau khi `CI` xanh):

| Commit | Tăng |
|---|---|
| `feat:` | minor |
| `fix:`, `perf:`, `refactor:`, `docs:`, `build:`, `test:`, `style:`, `chore:`, `revert:` | patch |
| `type!:` hoặc footer `BREAKING CHANGE:` | major (khi còn `0.x` chỉ tăng minor) |
| Không đúng chuẩn | patch (dự phòng, có cảnh báo trong summary của workflow) |

Lấy mức cao nhất trong các commit kể từ tag gần nhất. Chỉ thay đổi tài liệu/`.github`/`scripts` thì không phát hành. Thêm `[skip release]` vào commit để bỏ qua.

### Khi commit sai chuẩn lọt vào `main`

Pipeline không hỏng: commit đó được tính là patch. Nếu thực ra cần version cao hơn:

- GitHub -> Actions -> **Release** -> *Run workflow*: chọn `bump` (`minor`/`major`) hoặc nhập `version` (ví dụ `1.0.0`); hoặc
- thêm commit có footer `Release-As: X.Y.Z` (có thể dùng `git commit --allow-empty`).

Không sửa lịch sử `main`, không tạo tag bằng tay, không dùng `--no-verify`.

Thiết lập một lần cho chủ repo (khóa GPG, secrets, Pages, ruleset): xem [docs/RELEASING.md](docs/RELEASING.md).

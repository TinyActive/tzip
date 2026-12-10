# Phát hành tự động, kho APT/RPM và thiết lập một lần

## Tổng quan

```text
PR (squash) -> main -> workflow CI xanh -> workflow Release:
  version  : scripts/next-version.sh tính vX.Y.Z từ git tag + Conventional Commits
  build    : Linux x64 (deb, rpm, AppImage), Linux arm64 (deb, rpm), Windows x64 (NSIS, MSI, portable), macOS universal (dmg), CLI `tzip`
  release  : tạo tag + GitHub Release (kèm SHA256SUMS, ghi chú tự sinh)
  pages    : cập nhật kho apt/rpm có ký GPG trên nhánh gh-pages -> https://tinyactive.github.io/tzip/
```

Release chỉ chạy khi có thay đổi ảnh hưởng sản phẩm (không tính `*.md`, `docs/`, `.github/`, `scripts/`), chỉ cho commit là đầu `main`, và tag chỉ được tạo sau khi mọi build thành công. Chạy lại cùng commit không tạo bản trùng.

## Quy tắc version

Xem bảng trong [CONTRIBUTING.md](../CONTRIBUTING.md). Tóm tắt: `feat` -> minor, loại khác -> patch, `!`/`BREAKING CHANGE` -> major (minor khi còn 0.x), commit sai chuẩn -> patch kèm cảnh báo ở Summary của workflow. Bản đầu tiên (chưa có tag) dùng version trong `Cargo.toml` (`0.1.0`).

Ghi đè: chạy tay workflow **Release** (Actions -> Release -> Run workflow) với `bump` hoặc `version`; hoặc footer `Release-As: X.Y.Z` trong commit. Trong CI, version được ghi vào `Cargo.toml` tại runner (`scripts/apply-version.sh`), Tauri lấy từ đó (`tauri.conf.json` không có `version`); không có commit ngược vào repo.

## Thiết lập một lần cho chủ repo

1. **Khóa GPG của kho** (dùng riêng cho apt/rpm, không dùng khóa cá nhân):

   ```bash
   gpg --quick-generate-key "TZip Repository <contact@manhtuong.net>" rsa4096 sign never
   gpg --armor --export-secret-keys <FINGERPRINT> | gh secret set GPG_PRIVATE_KEY --repo TinyActive/tzip
   printf '%s' '<passphrase>' | gh secret set GPG_PASSPHRASE --repo TinyActive/tzip
   ```

   Sao lưu khóa bí mật và mật khẩu ở nơi an toàn: mất khóa thì người dùng phải nhập khóa mới. RSA 4096 được chọn để các bản rpm cũ vẫn xác minh được.

2. **Quyền workflow**: Settings -> Actions -> General -> Workflow permissions: *Read and write*.
3. **GitHub Pages**: sau lần Release đầu tiên tạo nhánh `gh-pages`, vào Settings -> Pages -> *Deploy from a branch* -> `gh-pages` / `(root)` (hoặc `gh api -X POST repos/TinyActive/tzip/pages -f 'source[branch]=gh-pages' -f 'source[path]=/'`).
4. **Bảo vệ `main`** (Settings -> Rules -> Rulesets): yêu cầu PR, các check `Conventional Commits` và `CI` phải pass, cấm force-push/xóa nhánh. Settings -> General -> Pull Requests: chỉ bật *Allow squash merging*, mặc định *Pull request title*.
5. Trên máy dev: `bash scripts/setup-hooks.sh`.

## Kho APT/RPM

Bố cục trên `gh-pages` (được tái tạo mỗi lần phát hành, giữ tối đa 5 phiên bản mỗi kiến trúc, lịch sử nhánh luôn là một commit duy nhất):

```text
index.html  tzip-archive-keyring.gpg|.asc  logo.png  .nojekyll
apt/dists/stable/{Release,InRelease,Release.gpg}  apt/dists/stable/main/binary-{amd64,arm64}/Packages(.gz)
apt/pool/main/t/tzip/*.deb  apt/tzip.list  apt/tzip.sources
rpm/tzip.repo  rpm/{x86_64,aarch64}/*.rpm  rpm/{x86_64,aarch64}/repodata/ (+ repomd.xml.asc)
```

APT dùng `apt-ftparchive` (một suite `stable`, component `main`, dùng chung cho Ubuntu và Debian); RPM dùng `createrepo_c`, ký từng gói bằng `rpmsign` và ký `repomd.xml` (`gpgcheck=1`, `repo_gpgcheck=1`).

## Xử lý sự cố

- **Release không chạy**: kiểm tra CI của commit đã xanh, commit có đổi mã nguồn, và xem Summary của job `Tính version` (lý do bỏ qua). Có thể chạy tay.
- **Version thấp hơn mong muốn** (commit sai chuẩn): chạy tay với `bump`/`version`, xem [CONTRIBUTING.md](../CONTRIBUTING.md).
- **Thiếu `GPG_PRIVATE_KEY`**: job `pages` fail, release GitHub vẫn đã tạo; thêm secret rồi *Re-run failed jobs*.
- **Tên gói deb/rpm khác `tzip`**: bước *Collect artifacts* fail có chủ đích; kiểm tra `productName` trong `tauri.conf.json`.
- **Kiểm tra cài đặt từ kho thật**: workflow `Verify package repository` (chạy tự động sau mỗi Release hoặc chạy tay) cài `tzip` từ kho đã công bố trong Ubuntu 22.04/24.04, Debian 12 (amd64 + arm64) và Fedora. RHEL/Rocky 9 không được hỗ trợ vì thiếu `webkit2gtk4.1`.
- **Thử cục bộ**: `scripts/next-version.sh` chạy được trên bất kỳ bản clone nào (in kết quả ra stdout); `scripts/check-commit-message.sh "<msg>"` kiểm tra thông điệp.

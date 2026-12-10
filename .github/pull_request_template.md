<!--
Tiêu đề PR PHẢI đúng chuẩn Conventional Commits vì nó trở thành commit trên main (squash merge)
và quyết định version phát hành tự động:
  feat(ui): ...   -> minor     fix(core): ...  -> patch     feat(core)!: ...  -> major (minor khi còn 0.x)
Xem CONTRIBUTING.md.
-->

## Mô tả

## Kiểm tra

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cd apps/desktop-ui && npm run typecheck && npm run lint && npm test && npm run build`
- [ ] Không sửa version trong code (CI tự tính từ git tag)

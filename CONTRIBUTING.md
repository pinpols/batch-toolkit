# 参与贡献（Contributing）

感谢你关注 **OttoK (`batch-toolkit`)**！提交变更前请先阅读 [AGENTS.md](AGENTS.md) 与 [docs/ENGINEERING.md](docs/ENGINEERING.md)。

## 开发环境

- **Node.js 26.15.1**（精确版本见 `.node-version` / `.nvmrc`）& **npm**
- **Rust 1.101.0**（含 `rustfmt`、`clippy`，精确版本见 `rust-toolchain.toml`）
- Tauri 2 桌面端依赖（Linux 需 `libwebkit2gtk-4.1-dev` 等，详见 `.github/workflows/ci.yml`）

## TypeScript 7 并行对照

根项目固定 TypeScript 6，`tools/ts7` 以独立私有锁文件固定 TypeScript 7.1.2，仅用于并行类型检查，不加入根依赖或工作区：

```sh
npm ci --prefix tools/ts7
npm --prefix tools/ts7 run typecheck
```

## 分支与提交规范

1. 从 `main` 切出短期语义分支（如 `feat/...`、`fix/...`、`docs/...`、`ci/...`），不要直接向 `main` 推送；
2. 启用仓库内置钩子：

```bash
git config core.hooksPath .githooks
```

3. 提交信息遵循 Conventional Commits（`feat:` / `fix:` / `refactor:` / `docs:` / `ci:` / `chore:`）。

## 提交前本地全量验证

```bash
npm run check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 开源协议

本项目基于 [Apache-2.0](LICENSE) 发布。提交 PR 即表示你同意你的贡献按 Apache-2.0 协议授权，并保证不引入与 Apache-2.0 不兼容的强传染协议（GPL / AGPL / SSPL 等）依赖。

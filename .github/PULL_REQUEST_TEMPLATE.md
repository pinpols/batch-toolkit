## 变更摘要

-

## 变更类型

- [ ] 功能新增（`feat`）
- [ ] 问题修复（`fix`）
- [ ] 重构 / 性能优化（`refactor` / `perf`）
- [ ] 文档 / CI / 工程规范（`docs` / `ci` / `chore`）

## 本地验证

- [ ] `npm run check`（红线检查 + Prettier + ESLint + Typecheck + Vitest + Build）
- [ ] `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

## 安全与协议核对

- [ ] 无敏感路径、密钥或真实业务数据进入代码/测试样本
- [ ] 如新增依赖，已确认兼容 `Apache-2.0`（无 GPL/AGPL/SSPL 传染协议）

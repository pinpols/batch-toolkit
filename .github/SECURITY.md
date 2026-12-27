# 安全策略（Security Policy）

## 支持范围

仅对最新 `main` 分支与最新 GitHub Release 版本提供安全修复。

## 报告安全漏洞

如发现潜在安全漏洞（例如路径穿越、命令注入、临时文件权限泄露、大文件解析 DoS 或依赖漏洞），**请勿**在公开 Issue 中直接披露细节：

1. 请通过 GitHub 仓库的 **Security → Advisories → Report a vulnerability**（私密漏洞报告）提交；
2. 报告中请尽量包含：受影响版本、复现步骤或最小脱敏样本、潜在影响评估；
3. 维护者将在收到报告后尽快确认、评估并发布修复版本。

## 安全红线

- OttoK（`batch-toolkit`）坚持 **100% 纯离线、零后端依赖** 原则，绝不主动上传用户数据文件或统计遥测；
- 所有写盘操作均经原子落盘与路径边界校验；
- 发版产物统一附带 `SHA256SUMS.txt` 与 GitHub SLSA Build Provenance 溯源证明。

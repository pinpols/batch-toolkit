# Changelog

All notable changes to **OttoK (`batch-toolkit`)** are documented in this file.

## [0.1.0] - 2026-12-25

### Added

- **Single-Core Streaming Engine (`crates/core`)**:
  - Smart file sniffing (line endings, UTF-8 BOM, delimiter, fixed-width byte length, paired `.chk`).
  - Streaming structural inspection with `SparseLineIndex` (O(1) seek for GB-scale files), column rules validation, and exact `i128` decimal totals.
  - `file-sidecar-manifest-v1` / `dispatch-sidecar-manifest-v1` `.chk` generation & verification (mandatory `SHA-256`, rejects `MD5` and path traversal) + directory batch verification.
  - Paginated & tail preview, streaming search & export, bad-row cleaning (`.clean`/`.bad`), BOM/EOL normalization, streaming split & merge.
  - Offline dual-file reconciliation with composite keys, ignored columns, amount tolerance, 128-bit fast row fingerprinting, and automatic 16-way external hash-partition fallback for >2M keys.
  - Offline multi-column masking, synthetic big-file generator with injectable bad rows, charset detection & transcoding (`GB18030`/`GBK`/`UTF-16` → `UTF-8`), zero-temp `.gz` inspect/compress/decompress, JSONL inspection, `.ottok-schema.json` contract & trailer verification, `.ottok-recipe.json` pipeline runner, column data profiling, and parallel multi-core directory inspection.
- **`ottok` CLI (`crates/cli`)**: 24 offline subcommands with structured JSON output and graceful pipe handling.
- **Tauri 2 Desktop Workbench (`src-tauri` + `src/`)**:
  - 3-group · 7-module Apple HIG desktop layout with atomic zero-flicker light/dark theme switching, `⌘K` command palette, Cron & 24h batch window overlap tools, `FileTemplate` JSON export, TenantPackage preset, and ArrivalGroup summary export.
  - Multi-menu concurrent task queue (`useTaskQueue`), lazy-mounted KeepAlive panels, bounded Rust concurrency limiter (`2..=4`), and concurrent output-path write guard.
  - Optional in-app one-click `ottok` CLI PATH installer/uninstaller (bundled inside release installers), strict CSP, `.chk` file association, reveal-in-Finder/Explorer, UI preference persistence, and global error recovery boundary.

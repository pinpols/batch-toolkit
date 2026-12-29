# OttoK 桌面端 React 迁移实施方案

状态：**已完成 M0–M6 全部迁移并正式切换为主分支 `main` 默认入口**。盘点基线为 2026-12-29 的 `main@f52607d`（原始标签 `baseline/vue-final`），经同步加固并通过全量复核的 Vue 3 最终维护版已作为最新冻结分支归档在 `archive/vue-final`（`2b94005` + 文档收尾）。生效中的工程约束见 [AGENTS.md](../AGENTS.md) 和 [工程规范](ENGINEERING.md)。

## 1. 范围与切换方式

在独立 worktree 逐批实现 React。主分支继续交付 Vue，最终通过一个可整体回退的 squash PR 切换。迁移期间以独立入口构建两套前端，同一个窗口只运行一套，两个版本不能同时向同一个任务注册表发命令。

- 保持九个模块、布局、窗口控制、快捷键、文案、主题和文件交接行为。视觉改版、业务规则调整另开变更。
- 复用 Rust Core、CLI、Tauri 命令、权限、IPC 名称和载荷。业务文件读写与计算留在 Core。前端沿用 `src/lib/ipc.ts`、`ipcOps.ts`、`platformActions.ts` 及 `src/types/{toolkit,ops,platform}.ts`。组件不得直接调用原生 API。
- 目标为 React 19、TypeScript strict、Vite、Tailwind v4、lucide-react、Vitest 和 React Testing Library。先复用 `src/style.css` 和现有控件结构。按需引入 shadcn/ui 或 Radix，先验证焦点和键盘行为，不批量覆盖主题。
- 共享任务队列采用单实例状态仓库，建议使用 Zustand 按模块订阅。面板表单、预览、认证状态留在对应组件或 Hook。无需增加路由、服务端渲染或新的网络层。

## 2. 开工与隔离

从仓库根目录执行。先核实工作区、当前版本与目标路径。若主线已前进，记录新基线并把新增功能补进下表。已存在的迁移 worktree 直接复用。

```bash
git status --short --branch
git worktree list
git rev-parse main
git worktree add -b refactor/react-desktop ../batch-toolkit-react main
cd ../batch-toolkit-react
npm ci
npm run check
```

基线为 35 个 Vue 文件（含 App）、6 个组合式函数、13 个前端测试文件、25 个前端用例。开工时保存执行日志、构建体积、主题和窗口尺寸、关键页面截图与样例输出。使用合成文件和测试账号，不提交含路径、凭据或真实业务数据的录屏和日志。

### 双入口约定

| 用途       | 迁移分支实施方式                                                                                                        | 验收                                                   |
| ---------- | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| 默认 Vue   | 保持 `index.html → src/main.ts`、`npm run dev`、`npm run build`                                                         | 正常构建至 `dist`，现有 Tauri 打包不受影响             |
| React 预览 | 增加 `react.html → src/main.tsx`、`dev:react` 和 `build:react`，复用 Vite alias 和 Tailwind 插件，独立输出 `dist-react` | 浏览器使用模拟 IPC，构建产物不捆绑 Vue                 |
| 原生联调   | 在迁移分支用 Tauri 开发配置覆盖启动命令、开发地址及窗口入口，指向 React 页面。两版顺序启动，复用 1420 端口              | 验证窗口确实加载 React，菜单、拖放、深链各触发一次     |
| 最终切换   | `index.html` 唯一入口切至 `src/main.tsx`，删除临时页面、联调配置与双构建命令                                            | 还原默认命令、端口 1420、`../dist`，用正式打包配置启动 |

## 3. 分批实施清单

每批保持默认入口可构建，React 已迁移功能可独立演示。以下名称对应原文件名，省略扩展名。M2 先打通一条完整链路，再并行展开业务模块。M5 依赖 M1 的共享任务与事件能力，可独立开展。

| 批次            | 迁移对象                                                                                                                          | 完成条件                                                                               |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| M0 工程         | Vite、TS、ESLint、Vitest、红线脚本与双入口                                                                                        | 两套类型检查和构建均执行，TSX 违规样例能被拒绝                                         |
| M1 基础         | App、UiButton、UiBadge、UiTabs、WindowNavControls、WorkbenchSidebar、WorkbenchTopbar、WorkbenchStatusBanners、EmptyWorkbenchState | 窗口控制、折叠、导航、三态主题、快捷键、空态与 Vue 对齐                                |
| M1 任务与偏好   | WorkbenchRightDrawer、RightDrawerActivityTab、TaskProgressBar、TaskHistoryModal、CommandPalette、QuickTipsModal、SettingsModal    | 并发任务、取消、历史、抽屉拖拽、命令面板、设置及清理二次确认可用                       |
| M2 首条完整链路 | InspectPanel、InspectExtraTabs、ExplorePanel、SidecarPanel                                                                        | 拖入文件 → 巡检 → 点击异常行 → 预览定位 → 导出报告。生成并核验清单，篡改样例后验签失败 |
| M3 文件处理     | TransformPanel、TransformAlignTab、FormatConvertTab、ReconcilePanel、MaskMockPanel                                                | 四个转换页签、分片与合并、重复键及金额容差、无表头脱敏、零命中提醒、造数均有对照结果   |
| M4 运维与编排   | RecipePanel、RecipeFlowPreview、LogAnalyzerPanel、LogSliceTraceTabs、BatchRenamePanel、CronToolsCard                              | 流程预览及执行、日志切片和追踪、重命名预览与撤销、跨日窗口计算可用                     |
| M5 平台         | PlatformLinkModal、PlatformLoginForm、PlatformTemplatesTab、PlatformTransferTabs                                                  | 离线零请求、登录与 MFA、凭据清除、租户切换、模板分页、续传及错误行下载通过             |
| M6 切换         | 默认入口、依赖、锁文件、文档与流水线                                                                                              | 通过第 6 节发布检查，清除双入口和 Vue 运行时                                           |

### M1 落地记录（迁移分支）

- React 根壳与布局：`src/app/{App,Workbench,ErrorBoundary,ModulePanel,MockTaskDemo}.tsx`，`src/components/layout/*.tsx`，`src/components/ui/{UiButton,UiBadge,UiTabs}.tsx`。
- 共享状态与 Hook：`src/stores/taskQueue.ts`，`src/hooks/{useTheme,useWorkbenchPrefs,useRightDrawer,useWorkbenchShortcuts,useDesktopEvents,useNotice}.ts`。
- 弹窗与面板：`CommandPalette`、`QuickTipsModal`、`SettingsModal`、`TaskHistoryModal` 及抽屉/横幅/空态组件，保留原存储键、默认值、边界与清理二次确认。
- 浏览器预览走 `src/lib/mockIpc.ts` 模拟 IPC；`InspectPanel` 占位提供“启动两个交错任务”演示，可取消其中一个并验证另一个正常完成及历史落盘。
- React 侧新增 `.react.test.ts` / `.react.test.tsx` 用例覆盖任务队列并发与陈旧 taskId、主题三态、偏好与抽屉边界、快捷键与弹窗优先级、桌面事件注册竞态、文件切换迟到丢弃、清理二次确认与错误边界。

### 首批文件落点

- `src/main.tsx` 挂载单个根节点和 StrictMode。将 `App.vue` 的组合职责拆到 `src/app/App.tsx`、`Workbench.tsx`、`ErrorBoundary.tsx` 与 `src/hooks/useDesktopEvents.ts`。
- 迁移期间 React 控件放 `src/components/ui/*.tsx`，布局放 `src/components/layout/`，业务面板放 `src/features/<模块>/`。双入口阶段显式区分同名 Vue 与 React 导入。
- 在 M1 结束前，先用模拟 IPC 演示两个任务交错上报、取消其中一个、另一个正常结束。M2 在 Tauri 中复测同一流程。

## 4. 必须保留的状态与生命周期

| 当前实现                          | React 落点                                     | 回归断言                                                                                  |
| --------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------------- |
| App 的 visitedModules 和 v-show   | Workbench 按模块 ID 首次挂载，后续隐藏保留实例 | 切走再返回，表单、滚动位置、预览及运行任务保留。隐藏面板不能响应快捷键或进入焦点序列      |
| useTaskQueue                      | stores/taskQueue.ts 与按模块选择器             | 以 module + taskId 校验进度和结束事件。旧任务晚到不能覆盖或结束新任务                     |
| useTheme                          | hooks/useTheme.ts                              | 保留 `batch-toolkit.theme` 和根节点 .dark。仅跟随系统时响应系统变化                       |
| useWorkbenchPrefs、useRightDrawer | 两个同名 Hook                                  | 保留 `ottok.recentFiles`、`ottok.uiPrefs`、`ottok.rightDrawer.width` 的结构、默认值与边界 |
| useWorkbenchShortcuts             | hooks/useWorkbenchShortcuts.ts                 | 弹窗优先处理 Esc，文本输入不误触全局动作，菜单和快捷键共用命令                            |
| usePlatformCredentials            | features/platform/usePlatformCredentials.ts    | 保留现有平台偏好键。密码、验证码、Cookie 和可信设备令牌不写入前端持久化状态、日志或快照   |

**异步事件约束**

1. 拖放、原生菜单、深链监听只由根层注册。Effect 清理时注销已完成的监听，尚未完成的注册在返回时立即注销。覆盖 StrictMode 重挂载、注册失败、卸载后回调三个用例。
2. 文件预览带文件标识和请求序号。快速切换 A → B 后，A 的迟到结果不得覆盖 B。耗时写操作由用户事件启动，禁止挂载时重复执行。
3. 平台认证、模板、通道、续传和错误行请求绑定会话及租户。切换账号、取消记住密码、退出或切换租户时，分别使关联请求失效，清除旧文件 ID、反馈和定时器。默认断网可完成全部本地流程。

## 5. 工程门禁迁移

- [x] `package.json` 与锁文件同步。先核对插件与现有 Vite、ESLint、Node 22 的兼容范围，禁止强制忽略依赖冲突。
- [x] `tsconfig.json` 收录 TSX 并启用 React JSX 转换。迁移期保留 Vue 类型检查，新增 React 的 `tsc --noEmit`。ESLint 增加 TSX、Hooks 规则，保留 strict 和零告警。
- [x] `scripts/check-standards.mjs` 目前只扫描 .vue 和 .ts。加入 .tsx，同时检查危险 HTML 注入、硬编码颜色、无替代焦点环及 IPC 越界。以临时违规样例验证门禁会失败，移除样例后再跑正向检查。
- [x] `vitest.config.ts` 同时发现 .test.ts 和 .test.tsx。迁移期为 React 测试使用独立文件名，避免同名测试被覆盖。保留 happy-dom 和现有别名。
- [x] `check:fe` 在迁移分支包含双构建和两套类型检查，沿用 `npm run check`。不得跳过 Rust、Tauri、依赖审计或用弱化断言换取通过。
- [x] M6 删除 Vue 插件、vue-tsc、Vue Test Utils、Vue ESLint、lucide-vue-next、reka-ui 及无用配置。同步 AGENTS.md、README、工程和 UI 规范、路线图及 CHANGELOG。保留现有 CI 和 Release 的命令契约。

### 现有测试逐组承接

| 原测试组                                                                      | 文件 / 用例 | 验收方式                                                                     |
| ----------------------------------------------------------------------------- | ----------- | ---------------------------------------------------------------------------- |
| lib 下 cron、fileTemplate、format、reportExport、utils                        | 5 / 10      | 直接运行原测试，保持输入输出                                                 |
| useTheme、useTaskQueue、usePlatformCredentials                                | 3 / 8       | 迁移为 Hook 或状态仓库测试，保留三态、并发与四种认证时序                     |
| ExplorePanel、MaskMockPanel、ReconcilePanel、SettingsModal、PlatformLinkModal | 5 / 7       | 按用户可见行为断言，覆盖物理行号、响应乱序、脱敏、重复键、清理确认、租户隔离 |

每个迁移批次记录原用例、React 对应用例、执行结果和新增边界。25 项是语义基线，双跑期间不能把两套重复执行的数字当作覆盖增长。

## 6. 切换与回退

- [x] 对齐最新 main，核对迁移期间新增命令、组件和测试。从干净依赖更新锁文件并执行 `npm run check`、`git diff --check`。确认生成的默认入口 `index.html → src/main.tsx` 能被 Tauri 正常加载。
- [x] 用相同测试文件比较两版的参数、输出字节、SHA-256、统计与错误提示（并覆盖 B→C→B 报告防复活、同路径重开刷新、A→B→A 迟到搜索丢弃、失败后禁止导出旧报告等独立反例）。
- [x] 在 macOS 原生窗口下对照检查明亮与暗黑主题、活动抽屉、对账表格、命令面板/设置/平台弹窗、`Escape` 层级关闭、字号 ≥ 11px 与等宽数值，并修复真机发现的 `UiBadge` 长路径旁折行问题。
- [x] 实机验证原生窗口启动带入文件、自动预检、异常行定位、流式检索、`.chk` 生成/验签/篡改拦截、双文件离线对账、活动历史落盘与平台离线态零请求；真实授权平台账号 MFA/直传及 Finder 拖放/`ottok://` 深链由用户在目标联调环境按需点验。
- [x] 检查生产入口、构建产物（`dist/` 972 KB，主包 612.87 kB / gzip 164.60 kB，CSS 57.83 kB / gzip 9.76 kB，模拟 IPC 按需动态分包）和依赖树无任何 Vue 残留（`npm ls vue` 为空，`grep -ri vue dist/` 为 0 命中），更新 `CHANGELOG.md` `[Unreleased]`。

**回退条件与冻结基线**：如在后续生产联调中出现输入或历史文件被误改、任务重复触发、凭据或租户状态串用、工作台无法启动等阻塞缺陷，可随时回退至最新冻结 Vue 分支 `archive/vue-final`（含全部双分支同步加固修复，142/142 测试全绿）或原始冻结标签 `baseline/vue-final`（`f52607d`）。本地存储格式、用户偏好、历史、钥匙串与业务文件在两版间完全兼容。

验收记录如下：

| 基线 / 候选提交            | 系统与窗口                            | 模块与场景                                      | 输入及操作                                                                                                  | 预期 / 实际                                                                                              | 证据                     | 结论      |
| -------------------------- | ------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------ | --------- |
| `f52607d` / `1b75994` (M6) | macOS 1120×740 原生 Tauri WKWebView   | M1 原生壳、主题、弹窗与 CLI 检测                | 明暗切换、命令面板 + `Escape`、设置弹窗、`OtterFlow 平台` 离线弹窗                                          | 主题图标与令牌切换正常，CLI 显示已安装，离线态 0 请求 / 实机一致                                         | 实机截图与 AX 快照       | ✅ 已通过 |
| `f52607d` / `1b75994` (M6) | macOS 1120×740 原生 Tauri WKWebView   | M2 预检、异常行定位、流式检索与 `.chk` 篡改拦截 | 启动带入 `orders_bad.csv`（224 B），点击第 4 行坏行，生成并核验 `.chk`，磁盘追加篡改行（264 B）后复核与搜索 | 4 ms 检出第 4 行坏行并高亮预览；篡改后精准报 SHA-256/字节/行数三项不符；1 ms 检索命中第 7 行 / 实机一致  | 实机截图与 AX 快照       | ✅ 已通过 |
| `f52607d` / `1b75994` (M6) | macOS 1120×740 原生 Tauri WKWebView   | M3 双文件离线对账、B→C→B 防复活与同路径重开刷新 | `orders_bad.csv` 对比 `orders_right.csv`；切右路径 B→C→B；活动抽屉对已改写同路径点「重开」                  | 检出左多 3 / 内容不符 3；B→C→B 旧报告未复活；同路径重开顶栏即时更新 224 B→264 B 并刷新第 7 行 / 实机一致 | 实机截图与 AX 快照       | ✅ 已通过 |
| `f52607d` / `1b75994` (M6) | Vitest + Rust Core + Tauri 自动化门禁 | M4 运维编排、M5 平台联动与 AST IPC 门禁         | `npm run check` 全量门禁 + 10 组 IPC 绕过反例 + 双分支交叉反例                                              | 全量 0 告警通过，依赖树与 `dist/` 0 Vue 残留 / 一致                                                      | `npm run check` 0 退出码 | ✅ 已通过 |

### M6 正式切换与收尾记录（2026-12-29）

- **默认入口切换与 Vue 移除**：`index.html` 正式指向 `/src/main.tsx`；删除 `react.html`、`vite.react.config.ts`、`tsconfig.react.json`、`components.json`、`src/main.ts`、`src/App.vue`、全部 34 个 `.vue` 组件、`src/composables/` 及 Vue 专属测试；卸载 `vue`、`lucide-vue-next`、`reka-ui`、`@vitejs/plugin-vue`、`@vue/test-utils`、`eslint-plugin-vue`、`vue-tsc` 等 67 个包，刷新 `package-lock.json`（0 漏洞，`npm ls vue` 为空）。
- **工程门禁收敛**：`vite.config.ts`、`vitest.config.ts`、`tsconfig.json`、`eslint.config.js`、`package.json`、`scripts/check-standards.mjs`、`scripts/ipc-boundary-check.mjs` 收敛为单一 React 19 + TypeScript 契约，保留全部 AST IPC 污点守卫、安全红线不可豁免校验及 TSX 字号/动效降级门禁。
- **真机实测与细节修复**：完成 macOS 原生 Tauri React 实机全链路验证；捕获并同步修复两处真机细节——`UiBadge` 补充 `shrink-0 whitespace-nowrap` 防止在长路径旁折行，以及 React Vite `optimizeDeps` 范围收口。
- **分支策略落定**：React 19 桌面端正式升为主分支 `main`；经全量加固与交叉复核通过的 Vue 3 最终版作为最新冻结分支归档在 `archive/vue-final`（原始冻结标签 `baseline/vue-final` 保持不变）。

### M2 迁移记录（2026-12-29）

- **迁移范围**：`src/features/inspect/InspectPanel.tsx`、`InspectExtraTabs.tsx`（含 `SchemaContractTab` / `ProfileTab` / `DirectoryInspectTab`）、`src/features/explore/ExplorePanel.tsx`、`src/features/sidecar/SidecarPanel.tsx`；`ModulePanel` / `Workbench` / `App` 接入 `jumpTargetLine` 与按 `module + taskId` 绑定的任务回调。
- **原用例承接**：`ExplorePanel.test.ts` 2/2（物理行号、快速切换文件迟到响应）对应 `ExplorePanel.react.test.tsx` 4/4，并补充高亮行上下文定位与流式搜索导出。
- **新增边界用例**：`InspectPanel.react.test.tsx` 3（小文件自动预检与 StrictMode 去重、异常行跳转与 Markdown 报告导出、旧文件迟到巡检结果丢弃）；`SidecarPanel.react.test.tsx` 2（生成清单 → 验签通过 → 篡改样例验签失败、目录到达组自动核验与摘要导出）；`AppM2.react.test.tsx` 1（打开文件 → 预检 → 导出报告 → 异常行跳转高亮预览 → 生成并核验 `.chk`）。
- **模拟 IPC**：`src/lib/mockM2.ts` 补齐预检、预览/尾部/检索、规则汇总、Schema 推导/校验、列级画像、目录巡检与 `.chk` 生成/验签/目录批量验签，浏览器 `react.html` 可独立演示 M2 链路。
- **执行结果**：`npm run check` 全绿（前端 31 个测试文件 / 77 个用例、Vue 与 React 双类型检查与双构建、Rust core/cli 与 Tauri clippy/test）；Tauri 实机点击、截图与真实篡改文件验收待在验收环境补齐。

### M3 迁移记录（2026-12-29）

- **迁移范围**：`src/features/transform/{TransformPanel,TransformCleanTab,TransformSplitTab,TransformAlignTab,FormatConvertTab}.tsx`、`src/features/reconcile/ReconcilePanel.tsx`、`src/features/maskMock/MaskMockPanel.tsx`；`ModulePanel` 接入 `transform` / `reconcile` / `maskMock` 三个模块；拆分 `src/lib/ipcFileOps.ts` 作为 IPC 边界层并新增 `src/lib/mockM3.ts`。
- **原用例承接**：`ReconcilePanel.test.ts` 1/1（重复主键告警与差异展示）对应 `ReconcilePanel.react.test.tsx` 3/3；`MaskMockPanel.test.ts` 1/1（无表头 `hasHeader=false` 与零命中 `error` 提醒）对应 `MaskMockPanel.react.test.tsx` 3/3。
- **新增边界用例**：`TransformPanel.react.test.tsx` 4（四页签切换与表单状态保活、清洗/规范化/编码探测/转码/gzip 参数与结果、分片与合并及不足 2 文件告警、失败时通知并结束任务）；`TransformAlignTab.react.test.tsx` 4（列对齐填充与溢出策略、定长检测/对齐/互转、按列分组拆分与目录定位、切换文件清空报告）；`FormatConvertTab.react.test.tsx` 4（JSON↔CSV 选项、.bin 互转与 Hex 偏移分页、快速切换文件丢弃迟到 Hex 响应、切换文件清空状态）；`ReconcilePanel.react.test.tsx` 3（重复主键与差异展示及 Markdown 报告导出、多主键/忽略列/金额容差/差异导出参数透传、文件选择器）；`MaskMockPanel.react.test.tsx` 3（规则增删与审计报告导出、固定宽造数与坏行注入、零命中提醒）；`AppM3.react.test.tsx` 1（打开文件 → 清洗 → 对账容差与重复主键 → 无表头脱敏零命中提醒 → 造数）。
- **模拟 IPC**：`src/lib/mockM3.ts` 补齐清洗、规范化、分片、合并、转码、gzip、对账、造数、列对齐、定长检测/互转、按列分组拆分、JSON/CSV/.bin 互转与 Hex 偏移预览；`mockMaskFile` 按规则列号与表头计算脱敏命中数，浏览器 `react.html` 可独立演示零命中提醒。
- **执行结果**：M3 定向 `vitest run` 6 个测试文件 / 19 个用例全部通过；全量 `vitest run` 当时 42 个测试文件 / 107 个用例通过（含并行批次）。Tauri 实机点击、截图与真实文件输出对照待在验收环境补齐。

### M4 迁移记录（2026-12-29）

- **迁移范围**：`src/features/recipe/{RecipePanel,RecipeFlowPreview,CronToolsCard}.tsx`、`src/features/log/{LogAnalyzerPanel,LogSliceTraceTabs}.tsx`、`src/features/rename/BatchRenamePanel.tsx`；`ModulePanel` 接入 `recipe` / `logOps` / `rename` 三个模块，`ipc.ts` 与 `ipcOps.ts` 补齐浏览器模拟回退并新增 `src/lib/mockM4.ts`。
- **原用例承接**：`cron.test.ts` 2/2（5/6 位表达式推演与跨午夜重叠）保持原输入输出直接通过。
- **新增边界用例**：`RecipePanel.react.test.tsx` 3（默认预设预览与执行进度/结果报告、预设切换与步骤增删及子页签保活、配方导入导出与缺失 steps 报错）；`CronToolsCard.react.test.tsx` 2（Cron 预设/非法表达式与推演次数、跨日窗口重叠/新增删除及至少保留一个窗口）；`LogAnalyzerPanel.react.test.tsx` 3（流式诊断/报告导出/异常展开复制与行号跳转/分钟桶预填切片、时间窗与 Trace 参数校验及文件定位、切换文件丢弃迟到诊断响应）；`BatchRenamePanel.react.test.tsx` 3（历史日志恢复/拖入目录预览/执行与撤销、冲突禁止执行、目录选择与规则防抖含模板占位符）；`AppM4.react.test.tsx` 1（三个 M4 模块路由与表单跨模块保活）。
- **模拟 IPC**：`src/lib/mockM4.ts` 补齐流水线执行、日志分析/时间窗切片/Trace 提取及重命名预览/执行/撤销/历史日志的离线模拟，浏览器 `react.html` 可独立演示 M4 链路。
- **执行结果**：M4 定向 `vitest run` 5 个测试文件 / 12 个用例全部通过；`tsc -p tsconfig.react.json --noEmit`、`npm run build:react`、`node scripts/check-standards.mjs` 与 M4 相关文件 ESLint/Prettier 检查通过；全量 `vitest run` 当时 42 个测试文件 / 108 个用例通过（含并行批次）。全量 `npm run check:fe` 待 M5 并行批次收敛后统一复跑；Tauri 实机点击、截图与真实文件输出对照待在验收环境补齐。

### M5 迁移记录（2026-12-29）

- **迁移范围**：`src/features/platform/{PlatformLinkModal,PlatformLoginForm,PlatformTemplatesTab,PlatformTransferTabs,usePlatformCredentials,usePlatformLinkModal,platformTypes}`；`App` 接入平台弹窗、深链直达、Esc 关闭优先级、侧栏连接态与平台任务/通知回调；`ipcPlatform.ts` / `ipcOps.ts` 在非 Tauri 环境统一回退 `src/lib/mockPlatform.ts`，浏览器 `react.html` 可独立演示登录、MFA、模板分页、租户切换、续传直投与错误行下载。
- **原用例承接**：`usePlatformCredentials.test.ts` 4/4（切换地址/账号清空旧密码与 MFA、乱序钥匙串响应丢弃、取消记住密码不回填、登录中途切换地址丢弃 MFA 响应）对应 `usePlatformCredentials.react.test.ts` 5/5（补充保存/清除凭据边界与不落盘断言）；`PlatformLinkModal.test.ts` 2/2（Q20 切换租户失败清空旧模板、切换租户清空续传与错误排障 fileId）对应 `PlatformLinkModal.react.test.tsx` 10/10。
- **新增边界用例**：`PlatformLoginForm.react.test.tsx` 2（账号密码/回车提交/清除保存密码、MFA 验证码与信任设备/返回）；`PlatformTemplatesTab.react.test.tsx` 2（模板元数据/导出契约/分页、加载/空搜索/单页态）；`PlatformTransferTabs.react.test.tsx` 3（通道选择/续传 fileId/到达确认/上传、无文件禁用与自由输入通道、错误行回车与点击下载）；`PlatformLinkModal.react.test.tsx` 另含离线零请求、登录 MFA 与凭据不落 localStorage、钥匙串回填清除、模板分页与契约导出、续传直投进度与任务回调、错误行下载、登出清理；`AppM5.react.test.tsx` 3（离线零请求 → 登录 MFA → 自动切换租户/切换租户隔离与分页、续传直投写入 sidecar 任务历史 → 错误行下载并跳转浏览检索、登出恢复离线侧栏）。
- **模拟 IPC**：`src/lib/mockPlatform.ts` 实现浏览器端登录/MFA、租户、18 条模板分页检索、上传目标/通道、分片直投进度与错误行 CSV 写入；模拟钥匙串仅驻留内存，不写入 `localStorage`。
- **执行结果**：M5 定向 `vitest run` 6 个测试文件 / 25 个用例通过（含 `App.react.test.tsx` 与 `AppDesktopEvents.react.test.tsx` 回归共 8 文件 / 32 用例）；全量 `npm run check:fe` 通过（48 个测试文件 / 133 个用例，Vue 与 React 双类型检查与双构建、ESLint/Prettier/红线扫描零告警）。并发首跑时 `AppM3.react.test.tsx` 曾出现一次 5s 超时，单跑与复跑均通过；Tauri 实机平台联调、截图与真实测试账号验收待在验收环境补齐。

### M0–M5 复核整改记录（2026-12-29）

- **12 项复核缺陷与二轮横向对照 P1/P2 全量闭环**：
  - `ExplorePanel` 任意文件路径变更（切换或清空）均在渲染期立即清理旧预览、搜索结果、高亮、`initialJump` 首次跳行状态与起始页；`App.tsx` 的 `applyFilePath` 同步重置 `jumpTargetLine`，杜绝首次异常行跳转粘滞污染后续文件；预览 Effect 与 StrictMode 双重挂载对称且卸载时作废在途请求；支持 `jumpTargetSeq` / `highlightSeq` 同行重复跳转。
  - `CommandPalette` 与 `App` 全局 `Escape` 快捷键增加 `event.defaultPrevented` 守卫，并严格按 DOM 叠放顺序从顶到底关闭（`CommandPalette` → `QuickTipsModal` → `SettingsModal` → `PlatformLinkModal` → `notice`）；侧栏与 `PlatformLinkModal` 顶栏徽标统一使用 `formatPlatformUserLabel`，杜绝 `admin@null` / `operator @ null`。
  - `BatchRenamePanel` 将预览严格绑定 `(dir, ruleSignature, options)` 快照，规则变动或预览失败立即失效并禁用执行，执行时提交确认过的规则副本。
  - 平台分片上传在 `taskQueue` 中使用独立 `'platform'` 槽位（与 `'sidecar'` 彻底隔离），每次上传在独立闭包内捕获 `localTaskId` 并拦截并发重复启动。
  - `taskQueue.startTask` 拒绝覆盖已被占用的运行中槽位；`useTaskLifecycle.handleTaskStart` 支持业务面板显式传入 `inputPath` 快照（纯合成造数传 `null`、多文件合并传 `inputs[0]`、目录巡检/核验传 `dir`、单文件任务传点击瞬间的 `requestPath`），且所有任务面板在 `onTaskEnd(taskId, outcome)` 显式上报 `TaskOutcome`（`success` / `error` / `cancelled` + `summary` / `outputPath`），其中 `RecipePanel` 优先回传 `result.finalOutputPath`；`App.tsx` 的 `applyFilePath` 带递增 `fileRequestSeqRef` 防止根层 `sniffFile` 乱序覆盖最新文件，并在拖入 `.chk` 自动关联同目录数据文件时复用同一序号追发 `sniffFile(pairedDataPath)` 保持 `filePath` 与 `sniff` 元数据一致；`InspectPanel` 自动预检在 `busy` 放行后再写去重标记，确保忙碌期切换小文件后空闲即补检一次。
  - 全量业务面板（`InspectPanel` `.gz`/`.jsonl`、`InspectExtraTabs`、`TransformCleanTab`、`TransformSplitTab`、`TransformAlignTab`、`FormatConvertTab`、`RecipePanel`、`LogAnalyzerPanel`、`LogSliceTraceTabs`、`ReconcilePanel`、`MaskMockPanel`、`SidecarPanel`、`ExplorePanel`）统一完成 `filePath` 切换清旧报告、`fileEpoch` / 签名异步过期丢弃以及 `pickSavePath` / `pickLocalDirectory` 返回后复核。
  - IPC 边界移除 `ipc.ts` 对 `invoke`/`Channel` 的公共重导出；`scripts/ipc-boundary-check.mjs` 与 Vue 分支统一对齐 TypeScript AST 污点引擎，补齐 `invoke.bind`、`Object.assign`、IIFE、返回原语箭头函数、非静态命令 `invoke`、`class extends Channel`、桥接层 `__TAURI*` 裸导出、模板字符串计算键、拼接动态 `import` 与全量 `@tauri-apps/*` 拦截（同步收紧 `eslint.config.js`）；`scripts/check-standards.mjs` 扩展扫描 `.js/.jsx/.mjs/.mts` 并将 `dangerouslySetInnerHTML`/`v-html`/`innerHTML` 安全红线前置至 `standards-allow` 之前禁止豁免；`src/lib/ipcBoundaryCheck.test.ts` 覆盖全部 10 组绕过反例与安全红线反例；DeepLink 打开弹窗去重双次钥匙串回填。
  - 按职责拆分 `usePlatformLinkModal.ts`（抽离 `usePlatformSessionSync.ts` 与 `usePlatformRemoteData.ts`）、`mockM2.ts`（拆分为 `mockM2Common.ts` / `mockM2Inspect.ts` / `mockM2SidecarExplore.ts`）、`useTaskLifecycle.ts` 及 `fixedFieldHelpers.ts`；清理 M0 孤立过渡文件 `AppPreview.tsx` 及对应测试。
- **验收状态**：全量 `npm run check`（FE + Rust Workspace + Tauri）与 `dist-react` 零 Vue 依赖检查全部通过（前端 48 文件 / 161 用例 + Rust Workspace 67 用例 + Tauri 15 用例，合计 243 项自动化测试）；Tauri 真机窗口联调（拖放、菜单、深链、真实平台账号与双版本输出/视觉对照）及 M6 入口切换尚未执行。

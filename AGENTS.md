# Otoha IME 工程开发规范

本仓库为 **Otoha 音羽输入法** 公开产品与运行时源码仓（`GPL-3.0-or-later`），与上游模型训练/科研仓（`Otoha-5M`）彻底物理分离，以 **OMP v2.0 模型包标准**（[docs/MODEL_STANDARD_V2.md](docs/MODEL_STANDARD_V2.md) 与 [schema/otoha-model-manifest-v2.schema.json](schema/otoha-model-manifest-v2.schema.json)）、**OLP v1.0** 与 **ORP v1.0** 为开放契约。

## 架构红线

1. **5 层工作区目录与反转后的编译期零网络边界**
   - **`crates/core/`（纯核心层：严格零网络、零 `#[cfg(target_os = ...)]`）**
     - `crates/core/otoha-inference/`（原 `otoha-rt`）：纯推理核心库，**零网络、零异步（`tokio`）、零 IPC、零 SQLite、零 ONNX Runtime（`ort`/`libloading`）、零 OMP v1.0**。承载纯 Rust Native SIMD SafeTensors 推理（W4A8 / W8A8）、DualEngram、可选稀疏 `JumpReLU` 特征补丁钩子（`sae_patch.rs`）、`LexiconQueryEngine`、全拼 A*、`OLP`/`ORP` 与 `OMP v2.0` 清单校验。
     - `crates/core/otoha-storage/`：零网络本地持久化库，管理主配置、`user_learning.db`（`0600`）、零明文 `stats.sqlite3`、`user_phrases.json`、纯本地 OpenPGP 加密 Trace（`pgp`）与每模型独立绑定的 SAE 补丁目录（`sae_patches/<model_id>/`）。
     - `crates/core/otoha-protocol/`：零网络 IPC 协议与共享类型单一信源，定义 Unix Socket NDJSON 控制面与推理面消息、统一错误码/校验/原子文件工具（过渡期仍保留 `--features ts-export` 供旧 Tauri Studio 零漂移校验）。
   - **`crates/ime-sdk/`（输入法前端共享 SDK：零网络，输出 C99 静态库）**
     - `crates/ime-sdk/otoha-session/`：**零外部 crate 依赖**（`cargo tree -p otoha-session --locked` 严格仅 1 行），通过稳定 C99 ABI（`include/otoha_session.h`）向 Fcitx5 及社区前端暴露 `SessionFsm` 与 `SessionContextStore`（产出 `libotoha_session.a`）。
     - `crates/ime-sdk/otoha-candidate-ui/`（原 `otoha-ui-renderer`）：零网络 Fluent 2 候选框布局、动效状态机与光栅化渲染器；保持 `[lib] name = "otoha_ui_renderer"`，继续输出 `libotoha_ui_renderer.a` 与 C99 头文件以维持前端静态链接兼容。
   - **`crates/daemon/`（常驻推理守护进程：反转后纳入编译期零网络审计）**
     - `crates/daemon/otoha-daemon/`（原 `otoha-runtime`，对外二进制名保持 `otoha-runtime`）：装配 `otoha-inference` + `otoha-storage`，通过单一 Unix Domain Socket 提供专用隔离低延迟 IME 推理、本地管理面与离线热加载。按重构路线，联网更新逻辑于 Phase 1 从守护进程彻底剥离后，`otoha-daemon` 正式纳入 `./tools/check-release-consistency.sh --check-zero-net` 强制零网络审计。
   - **`crates/control/`（控制面与更新层：全仓唯一允许联网的边界，含 `platform/` 适配缝）**
     - `crates/control/otoha-host/`（原 `otoha-svc`）：零网络、零 `pgp`，承载本机 IPC 客户端、二进制路径定位、桌面通知、体检与薄 `platform/` 适配缝，由 `otoha-cli` 与 `otoha-studio` 共享。
     - `crates/control/otoha-updater/`：**全仓唯一含 HTTP/TLS/OpenPGP 验签依赖的隔离模块**，统一封装签名目录拉取、Ed25519/OpenPGP 离线验签、SHA-256 下载、便携原子安装切槽与 5 秒健康回滚（仅在用户显式同意后发起网络请求），供 `otoha-cli` 与新版 GPUI `otoha-studio` 直接调用。
     - `crates/control/otoha-cli/`（原 `otoha-ctl`，对外二进制名保持 `otohactl`）：薄 CLI 壳，复用 `otoha-host` 与 `otoha-updater` 提供服务控制、诊断、本地包安装与在线更新。
   - **`crates/ui/`（桌面控件层：纯 GPUI，严格零网络、零 `#[cfg(target_os = ...)]`）**
     - `crates/ui/otoha-fluent-widgets/`（Phase 2 新增）：自研极简 Fluent 2 GPUI 控件原语库，不含平台分支与网络依赖。
   - **`apps/`（桌面控制面板）**
     - `apps/studio-gpui/`（**默认 Otoha Studio**，crate 与产出二进制名 `otoha-studio`）：纯 Rust GPUI 控制面板 + 单实例 Unix Socket + `ksni` 无窗常驻托盘，直连 `otoha-host` 与 `otoha-updater`。
     - `apps/studio/`（保留供参照的旧 Tauri + Vue 实现，crate 名 `otoha-studio-tauri`，供对照功能细节及社区 `frontends/windows-tsf/` 参考）。
   - **零网络审计硬约束**：`otoha-inference`、`otoha-session`、`otoha-candidate-ui`、`otoha-storage`、`otoha-protocol`、`otoha-host`、`otoha-daemon`（Phase 1 断网后）与 `otoha-fluent-widgets`（新增后）必须全部通过 `./tools/check-release-consistency.sh --check-zero-net` 的 `cargo tree` 零网络审计。

2. **单文件体量预算（防止巨型文件与 AI 堆砌）**
   - 所有**新建与重构**的控制面（`crates/control/*`）、守护进程路由（`crates/daemon/*`）与桌面 UI 代码（`crates/ui/*`、`apps/studio-gpui/*`），单个源码文件实行 **软上限 350 行 / 硬上限 500 行** 预算。
   - 触及软上限时按职责边界拆分子模块，禁止继续在单文件内堆砌路由分发、安装步骤或页面视图；历史存量巨文件在对应重构阶段按计划拆平，不在无关修复中混改。

3. **薄 `platform/` Trait 适配缝与平台维护边界**
   - 官方仅维护与发布 **Linux（Fcitx5 5.1+）便携归档 + `install.sh`**。
   - `crates/core/` 与 `crates/ui/` 严禁出现 `#[cfg(target_os = ...)]`；所有 OS 差异（服务托管、进程探测、单实例、托盘、默认路径）必须收口到控制面或桌面壳层内极薄的 `platform/` 模块（经 `PlatformHost`、`DesktopHost`、`StudioBackend` 等 trait 暴露）。
   - 主仓 `platform/` 目录仅维护 `mod.rs`、`linux.rs` 与 `unsupported.rs`；`frontends/macos/`、`frontends/windows-tsf/`、`frontends/windows-weasel/` 与 `packaging/windows/` 由社区基于稳定契约维护，不纳入官方 CI、`release.yml` 与发版一致性检查，协作契约见 [docs/PLATFORM_PORTING.md](docs/PLATFORM_PORTING.md)。

4. **OMP v2.0 强制内置基础词库与纯原生推理**
   - 运行时仅支持 **OMP v2.0**（单文件 `weights.safetensors`，纯 Rust Native SIMD），不再加载 ONNX Runtime 或 OMP v1.0（加载旧 V1 包时返回清晰升级提示）。
   - OMP v2.0 规范、JSON Schema、`otoha-inference` 校验器与 `tools/pack_omp.py` 统一强制要求内嵌基础词库 `lexicon.olex`、`manifest.lexicon`（非空对象）、`"olex_v1"` 能力与 `LICENSE-LEXICON.txt`；外部 `OLP v1.0` 通过 `LexiconStack` 自动覆盖/叠加，卸载后无缝回退。
   - SAE 稀疏 `JumpReLU` 特征补丁严格按 `model_id` + `checkpoint_sha256` 单模型绑定，禁止跨模型复用。

5. **禁止依赖研究仓目录**
   - 本仓库脚本、测试与打包流程不得硬编码研究仓 `Otoha-5M` 私有路径；模型与路径一律通过命令行参数或环境变量注入。

6. **最小化隐私存储与严格 ZDR 隐私模式原则**
   - 日志、诊断输出、配置文件与本地统计库 `stats.sqlite3` 绝不落盘任何用户输入的汉字、拼音或原始按键字符（`stats.sqlite3` 仅保存纯数值聚合计数）。
   - 本地用户输入习惯学习严格隔离在独立私有库 `user_learning.db`（`0600`）中；开启隐私模式（`privacy_mode = true`）或敏感态（`ComposeNoRecord`）后须由前端与运行时双重拦截，不读不写学习库、禁写统计库并清零绕过跨会话缓存（实现严格 ZDR）；清除学习记录时须物理删除主库与 `-wal`/`-shm`/`-journal` 并清零内存状态。

7. **版本号变更审批红线**
   - **除非获得用户明确授权，否则严禁擅自增加或修改任何软件/规范版本号**（包括 `Cargo.toml`、`tauri.conf.json`、`package.json`、`CMakeLists.txt`、`otoha-addon.conf`、`install.sh` 及规范版本等）。开发与修复默认沿用当前版本号，待用户明确指示发版或升版时再统一调整。

## 契约式文档注释规范（Anti-Slop Rustdoc 标准）

- **模块顶部速读卡（`//!`，强制每个新建/重构 `.rs` 文件具备，控制在 5–12 行）**：
  - 一句话讲清本模块职责与唯一事实源；
  - 明确核心不变量与边界约束（例如谁调用它、是否访问磁盘/网络/锁、明确不负责什么）。
- **所有 `pub` 结构体 / 枚举 / Trait / 公共函数（`///`，契约优先）**：
  - 首行摘要一句话说清对外提供什么能力及影响什么状态，严禁复读标识符（禁止写 `/// 获取配置` 这类空话）；
  - 按需用 1–3 条短句补充非显而易见的前置条件/调用约束、副作用（写盘、IPC、重启服务等）以及失败/回滚语义；
  - 配置项、协议字段与状态机核心字段须说明取值语义与默认值影响。
- **函数体内部与私有短函数（只写 Why，不写 What）**：
  - 语义自明的短私有函数不强求注释；
  - 凡涉及锁顺序、并发竞争、平台兼容坑、安全校验动机或反直觉设计决策处，必须用行内 `//` 说明原因；禁止逐行翻译代码字面逻辑（如 `// 遍历列表`、`// 返回结果`）。
- **机械护栏**：
  - 所有新建与重构的 crate（`otoha-fluent-widgets`、`apps/studio-gpui`，以及重构后的 `otoha-daemon`、`otoha-host`、`otoha-updater`、`otoha-cli`）须在 `lib.rs` / `main.rs` 顶部启用 `#![warn(missing_docs)]`，配合 `cargo clippy -- -D warnings` 校验公共 API 文档完整性；
  - 修改代码时必须同步更新紧邻契约注释，防止文档与实现漂移。
- **语言与禁止性能宣称红线**：
  - 所有新增、修改与重构的源码注释一律使用清晰、直白、专业的**简体中文**，仅保留通用标准技术术语、协议名、指标名与代码标识符（如 `SafeTensors`、`Beam-3`、`KV Cache`、`SQLite WAL`、`GPL-3.0-or-later` 等）；
  - 注释只说明设计意图、数据结构与边界条件，禁止写入“亚微秒级”“`< 50 μs`”“`0 ms`”“零堆分配”等性能宣称；
  - 面向终端用户的日志提示、错误文案与界面说明优先使用简体中文。

## 版本控制与提交树维护规范（`jj` / `git`）

本仓库为 `jj` + `git` 共置公开产品仓（远端 `origin`：`https://github.com/sakura-madoromi/otoha-ime.git`）。为保证运行时、控制面、前端与文档的每次迭代均可随时精确回退到稳定检查点，统一遵守以下约束：

- **高频小步提交（硬约束）**：坚持「完成一个自洽单元即封存一笔 `jj commit`」，**禁止**把多日、多阶段或多个子系统的改动长期堆在同一个未描述的 `@` 中等待“全部完工后再统一提交”。
  - **触发门槛**：每完成以下任一节点并在对应单测或构建通过后，**必须立即执行 `jj --no-pager commit -m "<type>(<scope>): <中文摘要>"`**：
    1. 单个独立功能子阶段（例如先完成 Schema/协议定义，再完成推理引擎，再完成 CLI、Fcitx5 前端或 Studio 界面）；
    2. 单个 Bug 修复、体检项、重构步骤或测试补齐；
    3. 官网/文档或配置更新；
    4. 当前工作区 `@` 累计改动已跨越 2 个以上顶级子系统（`crates/`、`frontends/`、`apps/`、`website/`、`schema/`、`tools/`、`packaging/`），或未提交变更超过约 15 个文件 / 1,000 行时，应立即停下来收口或 `jj split`，不再继续往上叠加无关新功能。
- **严禁在当前 `@` 顺手混改无关模块**：开发核心特性期间，若发现其他模块的独立问题或需要补充文档（如排障 FAQ、体检项），**不得**直接混写进当前工作区；应先将当前可用进度 `jj commit`（或 `jj describe` + `jj new`），或改完后立即用 `jj split <paths>` 抽离为独立提交。
- **尽早命名，善用 `jj` 演进历史**：开始一项改动后尽早用 `jj describe` 标明意图；过程中优先多打小提交留足安全回退点，待整段工作验证通过后再按需 `jj squash` / `jj split` 整理提交树，避免出现无描述大杂烩节点。自动化或非交互终端调用一律使用 `jj --no-pager` 与 `-m` 参数防止阻塞。
- **高风险改动前先封存基线**：在涉及协议变更（`otoha-protocol`）、C ABI 变更（`otoha-session` / `otoha-candidate-ui`）、IPC 重构或大规模 UI 改版前，先将当前可用状态提交为带清晰描述的基线节点，确保随时可回退。
- **保持对外提交可编译与分层有序**：对外保留在 `main` 血统上的提交应按「规范/独立叶 crate → 协议与核心后端 → CLI/前端/Studio → 文档」有序排列；变更 `otoha-protocol` 公共结构体字段时，同步提交下游最小适配或将受影响 crate 归入同一编译完备提交，避免制造无法编译的中间节点。
- **公开仓推送红线与推送前自检**：
  - 推送前先用 `jj --no-pager log -r 'main..@'` 复核所有待推提交，确保无无描述草稿、无空提交、无误暂存的本地构建产物、私钥/证书、大体积模型包或真实 `services/update-server/wrangler.toml`；
  - 确认依次通过 `./tools/check-release-consistency.sh --check-zero-net`、Rust 测试与 `clippy -- -D warnings`、受影响的前端/Studio 构建以及 `node website/scripts/sync-docs.mjs` 同步校验；
  - 待用户确认同步/发版时机后，通过 `jj bookmark set main -r <rev> && jj git push --bookmark main` 推送，不随意打 Tag。

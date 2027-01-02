---
title: "系统架构与跨平台共享核心"
description: "Otoha V2 的零网络物理隔离边界、跨平台 otoha-session C99 ABI 状态机、纯 Rust SIMD 运行时与 OMP/OLP/ORP 模块化资产体系。"
---

<!-- 自动同步自仓库 docs/ARCHITECTURE.md，请修改源文件后运行 pnpm sync -->
# Otoha IME 架构总览

> 本文与仓库 [`docs/ARCHITECTURE.md`](https://github.com/sakura-madoromi/otoha-ime/blob/main/docs/ARCHITECTURE.md) 单源同步。


本文件是 Otoha IME 仓库的**单页活文档**，用于快速定位 5 层 crate 职责、零网络边界、核心契约与架构不变量。调整模块边界或跨进程协议时须同步更新本页。

> **演进说明**：仓库已完成 5 层 crate 重组、`otoha-daemon` 彻底离线零网络化，以及纯 Rust GPUI 版 Otoha Studio（`crates/ui/otoha-fluent-widgets` + `apps/studio-gpui`）在 Linux 官方发版链路的正式切流；旧 `apps/studio` 暂留供 Windows 社区脚本过渡。

---

## 1. 目标 5 层架构与零网络边界

```mermaid
flowchart TB
    subgraph Core["1. core/（纯核心层：严格零网络、零 #[cfg(target_os)]）"]
        INF["otoha-inference\n纯 Rust SIMD 推理 / DualEngram\nSAE JumpReLU 补丁 / OLP / ORP / OMP v2.0"]
        STOR["otoha-storage\n配置 / user_learning.db / 零明文 stats\n本地 PGP Trace / SAE 补丁目录"]
        PROTO["otoha-protocol\nIPC 协议 / 错误码 / 原子文件与校验"]
    end

    subgraph Sdk["2. ime-sdk/（前端共享 SDK：零网络，输出 C99 静态库）"]
        SESS["otoha-session\n纯 std 会话状态机 (libotoha_session.a)"]
        CUI["otoha-candidate-ui\nFluent 2 候选框渲染器 (libotoha_ui_renderer.a)"]
    end

    subgraph Daemon["3. daemon/（常驻推理守护进程：Phase 1 起强制零网络）"]
        DMN["otoha-daemon (bin: otoha-runtime)\n专用低延迟 IME 推理线程 + 本地热加载"]
    end

    subgraph Control["4. control/（控制面与更新层：唯一允许联网边界）"]
        HOST["otoha-host\n零网络 IPC 客户端 / 体检 / PlatformHost 缝"]
        UPD["otoha-updater（唯一含 HTTP/TLS/OpenPGP 验签）\n签名目录 / 下载验签 / 原子安装切槽"]
        CLI["otoha-cli (bin: otohactl)\n薄 CLI 壳，直连 otoha-host 与 otoha-updater"]
    end

    subgraph Ui["5. ui/ & apps/（桌面控件与控制面板）"]
        FLU["otoha-fluent-widgets（零网络、零 #[cfg(target_os)]）\n纯 GPUI 0.3 Fluent 2 极简控件库"]
        STU["otoha-studio（apps/studio-gpui 默认版；保留 otoha-studio-tauri 参照）\n单实例 + ksni 托盘 + 6h 轮询 + 直连控制面与更新器"]
    end

    FC["frontends/fcitx5 & frontends/fcitx5-ui（Linux 官方主力）"]

    INF --> DMN
    STOR --> DMN
    PROTO --> DMN
    PROTO --> HOST
    HOST --> CLI
    HOST --> STU
    UPD --> CLI
    UPD --> STU
    FLU --> STU
    SESS --> FC
    CUI --> FC
    FC <-->|"Unix Socket (SO_PEERCRED)"| DMN
    CLI <-->|"Unix Socket"| DMN
    STU <-->|"Unix Socket"| DMN
```

---

## 2. 5 层目录、Crate 映射与产物契约

| 层级 | 目录 | Crate 名（原名） | 对外产物名 | 职责摘要与零网络边界 |
| :--- | :--- | :--- | :--- | :--- |
| `core` | `crates/core/otoha-inference` | `otoha-inference`（原 `otoha-rt`） | Rust lib（含 `otoha-tsf-engine` example） | 纯 Rust SIMD 推理、词库栈、规则沙箱与 OMP v2.0 校验；**强制零网络、零异步、零 SQLite、零 ORT** |
| `core` | `crates/core/otoha-storage` | `otoha-storage` | Rust lib | 主配置、`user_learning.db`（`0600`）、零明文 `stats.sqlite3`、短语、本地 PGP Trace 与 SAE 补丁目录；**强制零网络** |
| `core` | `crates/core/otoha-protocol` | `otoha-protocol` | Rust lib | Unix Socket NDJSON 协议、错误码、校验与原子文件工具；**强制零网络** |
| `ime-sdk` | `crates/ime-sdk/otoha-session` | `otoha-session` | `libotoha_session.a` + C99 header | `SessionFsm` 与 `SessionContextStore`；**强制纯 `std` 零外部依赖** |
| `ime-sdk` | `crates/ime-sdk/otoha-candidate-ui` | `otoha-candidate-ui`（原 `otoha-ui-renderer`） | `libotoha_ui_renderer.a` + C99 header | Fluent 2 候选框排版、动效状态机与光栅化渲染；**强制零网络** |
| `daemon` | `crates/daemon/otoha-daemon` | `otoha-daemon`（原 `otoha-runtime`） | `bin: otoha-runtime` | 常驻低延迟 IME 推理、本地配置与热加载；**Phase 1 剥离 `otoha-updater` 后纳入强制零网络审计** |
| `control` | `crates/control/otoha-host` | `otoha-host`（原 `otoha-svc`） | Rust lib | 本机 IPC 客户端、二进制定位、体检与 `PlatformHost` 适配缝；**强制零网络、零 `pgp`** |
| `control` | `crates/control/otoha-updater` | `otoha-updater` | Rust lib | **全仓唯一含网络/TLS/OpenPGP 验签依赖**：签名目录、离线验签、下载与原子安装切槽 |
| `control` | `crates/control/otoha-cli` | `otoha-cli`（原 `otoha-ctl`） | `bin: otohactl` | 薄 CLI 壳，统一提供服务托管、诊断、便携包安装与更新 |
| `ui` | `crates/ui/otoha-fluent-widgets` | `otoha-fluent-widgets` | Rust lib | 纯 GPUI 0.3 Fluent 2 极简控件库；**强制零网络、零 `tokio`、零 `#[cfg(target_os)]`** |
| `apps` | `apps/studio-gpui`（保留 `apps/studio` 供参照） | `otoha-studio`（参照版 `otoha-studio-tauri`） | `bin: otoha-studio` | 默认原生 GPUI 控制面板（单实例 + `ksni` 无窗托盘 + 直连 `otoha-host` 与 `otoha-updater`） |
| `frontends` | `frontends/fcitx5*`、`macos`、`windows-*` | C++ / Swift / C++ TSF | 平台输入法插件 | 官方仅维护 Linux `fcitx5` 与 `fcitx5-ui`；`macos` 与 `windows-tsf` 为社区维护前端 |

---

## 3. 核心开放契约

1. **三类开放资产包**：
   - **OMP v2.0（原生模型包）**：[MODEL_STANDARD_V2.md](/spec/omp-v2) 与 [otoha-model-manifest-v2.schema.json](https://github.com/sakura-madoromi/otoha-ime/blob/main/schema/otoha-model-manifest-v2.schema.json)。单文件 `weights.safetensors`（纯 Rust Native SIMD，支持 `W8A8`、`W4G32` 与 Engram）+ 强制内嵌 `lexicon.olex` 基础词库。
   - **OLP v1.0（独立词库包）**：[LEXICON_STANDARD_V1.md](/spec/olp-v1) 与 [otoha-lexicon-manifest-v1.schema.json](https://github.com/sakura-madoromi/otoha-ime/blob/main/schema/otoha-lexicon-manifest-v1.schema.json)。通过 `LexiconStack` 跨模型叠加覆盖基础词库，卸载无缝回退。
   - **ORP v1.0（Rhai 规则包）**：[RULE_STANDARD_V1.md](/spec/orp-v1) 与 [otoha-rule-manifest-v1.schema.json](https://github.com/sakura-madoromi/otoha-ime/blob/main/schema/otoha-rule-manifest-v1.schema.json)。基于 `rhai_otoha_v1` 强沙箱并保护 `source == "user"` 用户主权。
2. **单模型绑定 SAE 特征补丁**：稀疏 `JumpReLU` 补丁按 `model_id` + `checkpoint_sha256` 绑定于 `<data_dir>/sae_patches/<model_id>/`，支持热挂载与停用，禁止跨模型复用。
3. **跨平台前端与移植契约**：`otoha-session` C99 ABI 接入流程见 [FRONTEND_SESSION_FSM.md](https://github.com/sakura-madoromi/otoha-ime/blob/main/docs/FRONTEND_SESSION_FSM.md)；macOS / Windows 社区维护者的 `PlatformHost` / `StudioBackend` 适配缝与 `jj rebase` 协作流见 [PLATFORM_PORTING.md](https://github.com/sakura-madoromi/otoha-ime/blob/main/docs/PLATFORM_PORTING.md)。

---

## 4. 原生推理引擎分层（`crates/core/otoha-inference/src/engine/neural/backend/native/`）

| 文件 / 目录 | 职责 |
| :--- | :--- |
| `mod.rs`、`safetensors.rs` | OMP v2.0 单文件 SafeTensors 零外部依赖解析、边界校验与解析 RoPE 生成 |
| `sae_patch.rs` | 可选稀疏 `JumpReLU` 特征补丁加载、SHA-256 绑定校验与因果位点干预钩子 |
| `w4a8.rs`、`pool.rs` | Group-32 `W4A8` SIMD 微内核（AVX-512 VNNI / AVX2 / NEON `dotprod` / 标量回退）与用户态线程池 |
| `ops/`、`engine/` | 动态量化、分片矩阵乘、注意力、归一化原语及上下文编码器/自回归解码器前向执行 |

---

## 5. 必须守住的架构不变量

- **物理零网络边界**：除 `crates/control/otoha-updater` 及其显式控制面调用方外，核心层、SDK 层、控件层与完成 Phase 1 断网后的 `otoha-daemon` 均由 `./tools/check-release-consistency.sh --check-zero-net` 在编译期强制审计零网络依赖；所有网络行为须经用户显式同意。
- **纯 `std` 前端核心**：`otoha-session` 严禁引入任何外部 crate，确保静态库体积最小且无传递依赖冲突。
- **隐私与严格无痕（ZDR）**：密码框、隐私模式与敏感态（`ComposeNoRecord`）由前端与守护进程双重拦截，不读不写学习库、禁写统计库并对明文缓冲执行易失写零。
- **工程可维护性护栏**：新建/重构控制面与 UI 源码遵守 350/500 行体量预算、契约式 Rustdoc 规范及 `#![warn(missing_docs)]` 机械检查。
- **产品仓与科研仓边界**：`Otoha-5M` 负责语料、训练、SAE 提取与导出，`otoha-ime` 专注运行时、前端、控制面与打包，两仓仅通过开放包标准交互。

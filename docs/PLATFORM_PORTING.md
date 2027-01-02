# Otoha 跨平台移植与低冲突协作契约

本文面向 **macOS**（`frontends/macos/`）与 **Windows**（`frontends/windows-tsf/`、`frontends/windows-weasel/`）社区维护者，定义主仓与第三方平台之间的稳定契约、薄 `platform/` 适配缝及低冲突 `jj rebase` 协作流。

---

## 1. 维护边界与零冲突分层原则

- **主仓官方范围**：官方 CI、预编译发版与发版一致性检查仅覆盖 **Linux（Fcitx5 5.1+）** 及跨平台核心库。
- **跨平台绝对纯净区**：`crates/core/`（推理、存储、协议）与 `crates/ui/`（GPUI Fluent 2 控件）严禁出现任何 `#[cfg(target_os = ...)]` 条件编译。
- **平台差异单点收口**：操作系统差异只允许存在于各平台独立前端目录（`frontends/<os>/`）以及控制面/桌面壳层的薄 `platform/` 模块中。主仓 `platform/` 仅维护 `mod.rs`、`linux.rs` 与 `unsupported.rs`；社区分支新增独立 `macos.rs` / `windows.rs`，避免直接改写 `linux.rs`。

---

## 2. 稳定跨平台契约

### 2.1 `otoha-session` C99 ABI（会话状态机）
- **源码与产物**：`crates/ime-sdk/otoha-session/`，编译为静态库 `libotoha_session.a`，公开头文件 `include/otoha_session.h`。
- **保证**：严格纯 Rust `std`（零外部 crate 依赖），对外仅暴露不透明句柄 `OtohaSessionFsm*`、`OtohaContextStore*` 与只读视图 `OtohaStrView`，析构时自动易失写零敏感缓冲。完整接入流程见 [FRONTEND_SESSION_FSM.md](./FRONTEND_SESSION_FSM.md)。

### 2.2 `otoha-candidate-ui` C99 ABI（Fluent 2 候选框光栅渲染器）
- **源码与产物**：`crates/ime-sdk/otoha-candidate-ui/`，保持 `[lib] name = "otoha_ui_renderer"`，输出静态库 `libotoha_ui_renderer.a` 与头文件 `include/otoha_ui_renderer.h`。
- **用法**：输入候选列表、主题与动效状态，输出 RGBA 像素帧与重绘请求，供 macOS / Windows 原生悬浮窗直接贴图，无需重写排版与动效状态机。

### 2.3 `otoha-protocol`（强类型本地通信协议）
- **源码位置**：`crates/core/otoha-protocol/`，定义推理请求/响应、修订矩阵、隐私/敏感态标记、配置与错误码的单一信源。
- **传输无关性**：消息体为换行分隔 JSON（NDJSON），Linux/macOS 默认走同 UID 校验的 Unix Domain Socket，Windows 可在薄前端或本地桥接进程（如 `crates/core/otoha-inference/examples/otoha-tsf-engine`）上按需复用 Named Pipe 或 stdio。

---

## 3. 控制面与 Studio 平台适配缝

| 适配缝 Trait | 所在模块 | 职责边界 | 主仓内置实现 | 社区分支扩展方式 |
| :--- | :--- | :--- | :--- | :--- |
| `PlatformHost` | `crates/control/otoha-host/src/platform/` | 常驻进程/服务托管（`systemd --user` / `launchd` / Windows 服务或进程探测）、可执行文件定位、系统体检与桌面通知 | `linux.rs`、`unsupported.rs` | 新增 `macos.rs` 或 `windows.rs`，仅在 `mod.rs` 增加 1 行 `#[cfg(target_os = ...)]` 路由 |
| `DesktopHost` | `apps/studio-gpui/src/platform/`（Phase 2–3） | 单实例防多开唤醒、系统托盘（SNI / NSStatusItem / Shell_NotifyIcon）与关窗常驻生命周期 | `linux.rs`、`unsupported.rs` | 按平台新增独立文件实现 trait，零修改 `state/` 与 `ui/` |
| `StudioBackend` | `apps/studio-gpui/src/platform/`（Phase 2–3） | 控制面板向本地引擎读写配置、切换模型、管理词库/短语/补丁的后端桥接（默认连接 `otoha-host` IPC，亦可对接 Windows 离线引擎） | `linux.rs`（IPC 默认实现） | 在新文件中为本地引擎桥接实现 trait，复用全部 GPUI 页面与无头状态机 |

---

## 4. 低冲突 `jj rebase` 协作流

为避免随主仓演进频繁解冲突，社区平台分支应遵守以下约定：

1. **优先新增文件，最小化改动共享文件**：平台专属逻辑放进 `frontends/<os>/` 或 `platform/<os>.rs`；若需扩展 `otoha-protocol` 字段或 `PlatformHost` 方法，拆为独立小提交先向主仓提 PR。
2. **严禁修改版本号**：沿用根 `Cargo.toml` 的 `[workspace.package].version`，切勿在平台分支中私自升版。
3. **日常同步与自检命令**：

```bash
# 拉取上游主分支并将平台分支提交树干净变基到最新 main@origin
jj --no-pager git fetch
jj --no-pager rebase -s <your-branch-root> -d main@origin

# 验证跨平台核心与前端 SDK 在当前分支下保持编译与测试通过
cargo test --locked -p otoha-inference -p otoha-session -p otoha-candidate-ui -p otoha-protocol
```

//! 控制面与宿主机服务共享的结构化错误类型（错误码单源定义于 `otoha_protocol::error_code::ErrorCode`）。
//!
//! 职责：将 IPC 连接失败、参数错误与内部异常归一化为可映射至 CLI 退出码和 `--json` 信封的 `CtlError`。
//! 边界：纯内存数据类型，不执行任何 I/O 或日志输出。
//!
//! 许可证：GPL-3.0-or-later

pub use otoha_protocol::error_code::ErrorCode;
use std::fmt;

/// 携带结构化错误码与简体中文可读说明的控制面错误类型。
#[derive(Debug, Clone)]
pub struct CtlError {
    /// 供 CLI 退出码与前端分支判别的稳定错误码。
    pub code: ErrorCode,
    /// 面向终端用户或调用方展示的错误详情。
    pub message: String,
}

impl CtlError {
    /// 构造指定错误码与说明文本的 `CtlError`。
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// 构造 `INVALID_ARGUMENT` 参数错误。
    pub fn invalid_argument(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, msg)
    }

    /// 构造 `RUNTIME_OFFLINE` 守护进程离线错误。
    pub fn runtime_offline(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::RuntimeOffline, msg)
    }

    /// 构造 `TASK_BUSY` 并发任务冲突错误。
    pub fn task_busy(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::TaskBusy, msg)
    }

    /// 构造 `CONSENT_REQUIRED` 未授予联网同意错误。
    pub fn consent_required(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::ConsentRequired, msg)
    }

    /// 构造 `SIGNATURE_INVALID` 离线验签或摘要校验失败错误。
    pub fn signature_invalid(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::SignatureInvalid, msg)
    }

    /// 构造 `NETWORK_ERROR` 网络请求失败错误。
    pub fn network(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::NetworkError, msg)
    }

    /// 构造 `UNSUPPORTED_PLATFORM` 平台不支持错误。
    pub fn unsupported(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnsupportedPlatform, msg)
    }

    /// 构造 `INTERNAL_ERROR` 未归类内部错误。
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InternalError, msg)
    }

    /// 序列化为 `--json` 失败响应信封（`{"ok": false, "code": ..., "error": ...}`）。
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "ok": false,
            "code": self.code.as_str(),
            "error": self.message,
        })
    }

    /// 从 `anyhow::Error` 归类转换：优先保留错误链中内嵌的 `CtlError`，否则交由共享分类器归类。
    pub fn from_anyhow(err: anyhow::Error) -> Self {
        if let Some(ctl) = err.downcast_ref::<CtlError>() {
            return ctl.clone();
        }
        if let Some(ctl) = err.chain().find_map(|c| c.downcast_ref::<CtlError>()) {
            return Self::new(ctl.code, err.to_string());
        }
        let msg = err.to_string();
        Self::new(ErrorCode::classify_message(&msg), msg)
    }
}

impl fmt::Display for CtlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CtlError {}

/// 控制面统一结果别名，错误类型固定为 [`CtlError`]。
pub type CtlResult<T> = std::result::Result<T, CtlError>;

//! `otoha-updater` 结构化错误类型（复用 `otoha_protocol::error_code::ErrorCode` 单源错误码与分类器）。
//!
//! 职责：为签名校验、权限门控、并发任务冲突与网络下载失败提供带稳定机器错误码的错误封装。
//! 边界：纯内存错误类型，不执行 I/O 或日志打印。
//!
//! 许可证：GPL-3.0-or-later

pub use otoha_protocol::error_code::ErrorCode as UpdaterErrorCode;
use std::fmt;

/// 携带机器可读错误码与简体中文说明的更新服务错误。
#[derive(Debug, Clone)]
pub struct UpdaterError {
    /// 供控制面与 CLI 退出码映射的稳定错误码。
    pub code: UpdaterErrorCode,
    /// 面向终端用户展示的错误详情。
    pub message: String,
}

impl UpdaterError {
    /// 构造指定错误码与说明文本的更新错误。
    pub fn new(code: UpdaterErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// 构造 `INVALID_ARGUMENT` 参数或状态前置错误。
    pub fn invalid_argument(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::InvalidArgument, msg)
    }

    /// 构造 `TASK_BUSY` 并发下载或检查冲突错误。
    pub fn task_busy(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::TaskBusy, msg)
    }

    /// 构造 `CONSENT_REQUIRED` 未授予联网同意门控错误。
    pub fn consent_required(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::ConsentRequired, msg)
    }

    /// 构造 `SIGNATURE_INVALID` OpenPGP 验签或 SHA-256 校验失败错误。
    pub fn signature_invalid(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::SignatureInvalid, msg)
    }

    /// 构造 `NETWORK_ERROR` 网络传输或镜像不可用错误。
    pub fn network(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::NetworkError, msg)
    }

    /// 构造 `UNSUPPORTED_PLATFORM` 平台不支持自更新错误。
    pub fn unsupported(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::UnsupportedPlatform, msg)
    }

    /// 构造 `INTERNAL_ERROR` 未归类内部错误。
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(UpdaterErrorCode::InternalError, msg)
    }

    /// 从 `anyhow::Error` 提取内嵌 `UpdaterError` 或按共享规则归类错误码。
    pub fn from_anyhow(err: &anyhow::Error) -> Self {
        if let Some(ue) = err.downcast_ref::<UpdaterError>() {
            return ue.clone();
        }
        if let Some(ue) = err.chain().find_map(|c| c.downcast_ref::<UpdaterError>()) {
            return Self::new(ue.code, err.to_string());
        }
        let msg = err.to_string();
        Self::new(UpdaterErrorCode::classify_message(&msg), msg)
    }
}

impl fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UpdaterError {}

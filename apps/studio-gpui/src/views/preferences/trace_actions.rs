//! OpenPGP 诊断语料采集交互逻辑：公钥校验、敏感词校验提交、10 秒异步倒计时与 RFC3339 时间戳。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::Context;
use otoha_fluent_widgets::ToastTone;

use crate::data::{
    StudioActionExt, TraceCaptureConfigPatch, contains_pgp_private_key_block,
    validate_blocked_keywords,
};
use crate::shell::StudioAppShell;

use super::state::PreferencesViewState;

/// 校验并追加一条 OpenPGP 诊断采集敏感词拦截条目。
pub(super) fn submit_trace_keyword(shell: &mut StudioAppShell, cx: &mut Context<StudioAppShell>) {
    let input = cx.global::<PreferencesViewState>().trace_keyword_input.clone();
    let raw = input.read(cx).text().trim().to_owned();
    if raw.is_empty() {
        return;
    }
    let (online, mut current) = shell.controller().with_state(|s| {
        (s.snapshot.runtime_online, s.snapshot.trace_capture.blocked_keywords.clone())
    });
    if !online {
        return;
    }
    if current.iter().any(|w| w.eq_ignore_ascii_case(&raw)) {
        cx.global_mut::<PreferencesViewState>().trace_keyword_error.clear();
        input.update(cx, |i, cx| i.set_text("", cx));
        cx.notify();
        return;
    }
    current.push(raw);
    match validate_blocked_keywords(&current) {
        Ok(validated) => {
            cx.global_mut::<PreferencesViewState>().trace_keyword_error.clear();
            shell.controller().dispatch_ext(StudioActionExt::PatchTraceCapture(
                TraceCaptureConfigPatch { blocked_keywords: Some(validated), ..Default::default() },
            ));
            input.update(cx, |i, cx| i.set_text("", cx));
        }
        Err(err) => {
            cx.global_mut::<PreferencesViewState>().trace_keyword_error = err.to_string();
        }
    }
    cx.notify();
}

/// 打开两步授权弹窗；若已配置既有公钥且守护进程在线，自动触发一次公钥校验。
pub(super) fn open_consent_modal(
    shell: &mut StudioAppShell,
    initial_public_key: &str,
    online: bool,
    cx: &mut Context<StudioAppShell>,
) {
    stop_consent_countdown(cx);
    let keyfile_input = {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_open = true;
        st.consent_step = 1;
        st.consent_key_raw = initial_public_key.trim().to_owned();
        st.consent_validating = false;
        st.consent_key_error.clear();
        st.consent_validated_key = None;
        st.consent_gpg_guide_open = false;
        st.consent_remaining_secs = 10;
        st.consent_checked_manifest = false;
        st.consent_checked_private_key = false;
        st.consent_saving = false;
        st.trace_keyfile_input.clone()
    };
    keyfile_input.update(cx, |i, cx| i.set_text("", cx));
    if online && !initial_public_key.trim().is_empty() {
        validate_pasted_key(shell, cx);
    }
    cx.notify();
}

/// 取消并重置第 2 步 10 秒倒计时任务。
pub(super) fn stop_consent_countdown(cx: &mut Context<StudioAppShell>) {
    let st = cx.global_mut::<PreferencesViewState>();
    st.consent_countdown_seq = st.consent_countdown_seq.wrapping_add(1);
    st.consent_countdown_task = None;
    st.consent_remaining_secs = 10;
}

/// 启动第 2 步真实 10 秒异步倒计时（每秒刷新视图直至归零）。
pub(super) fn start_consent_countdown(cx: &mut Context<StudioAppShell>) {
    let seq = {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_countdown_seq = st.consent_countdown_seq.wrapping_add(1);
        st.consent_remaining_secs = 10;
        st.consent_countdown_seq
    };
    let task = cx.spawn(async move |this, cx| {
        for _ in 0..10 {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep_going = this
                .update(cx, |_shell, cx| {
                    let next_remaining = {
                        let st = cx.global_mut::<PreferencesViewState>();
                        if !st.consent_open || st.consent_step != 2 || st.consent_countdown_seq != seq
                        {
                            return false;
                        }
                        if st.consent_remaining_secs > 0 {
                            st.consent_remaining_secs -= 1;
                        }
                        st.consent_remaining_secs
                    };
                    cx.notify();
                    next_remaining > 0
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        }
    });
    cx.global_mut::<PreferencesViewState>().consent_countdown_task = Some(task);
}

/// 校验粘贴区的 ASCII Armored OpenPGP 公钥。
pub(super) fn validate_pasted_key(shell: &mut StudioAppShell, cx: &mut Context<StudioAppShell>) {
    let trimmed = cx.global::<PreferencesViewState>().consent_key_raw.trim().to_owned();
    if trimmed.is_empty() {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_validated_key = None;
        st.consent_key_error =
            "请先粘贴 ASCII Armored OpenPGP 公钥，或导入 .asc / .pub / .gpg 公钥文件".to_owned();
        cx.notify();
        return;
    }
    if contains_pgp_private_key_block(&trimmed) {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_validated_key = None;
        st.consent_key_error = "检测到 OpenPGP 私钥块！请立即清除并仅导入公钥（-----BEGIN PGP PUBLIC KEY BLOCK-----），切勿将私钥交给 Otoha。".to_owned();
        cx.notify();
        return;
    }
    apply_key_validation(shell, StudioActionExt::ValidateTracePublicKey(trimmed), cx);
}

/// 校验输入框中指定的本地 `.asc` / `.pub` / `.gpg` 公钥文件路径。
pub(super) fn validate_key_file(shell: &mut StudioAppShell, cx: &mut Context<StudioAppShell>) {
    let input = cx.global::<PreferencesViewState>().trace_keyfile_input.clone();
    let path = input.read(cx).text().trim().to_owned();
    if path.is_empty() {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_validated_key = None;
        st.consent_key_error = "请先填写本地 .asc / .pub / .gpg 公钥文件路径".to_owned();
        cx.notify();
        return;
    }
    apply_key_validation(shell, StudioActionExt::ValidateTracePublicKeyFile(path), cx);
}

fn apply_key_validation(
    shell: &mut StudioAppShell,
    action: StudioActionExt,
    cx: &mut Context<StudioAppShell>,
) {
    {
        let st = cx.global_mut::<PreferencesViewState>();
        st.consent_validating = true;
        st.consent_key_error.clear();
        st.consent_validated_key = None;
    }
    shell.controller().dispatch_ext(action);
    let (validated, err_msg) = shell.controller().with_state(|s| {
        let err = s
            .toast
            .as_ref()
            .filter(|t| t.tone == ToastTone::Error)
            .map(|t| t.message.trim_start_matches("操作失败：").to_owned());
        (s.snapshot.last_validated_trace_key.clone(), err)
    });
    let st = cx.global_mut::<PreferencesViewState>();
    st.consent_validating = false;
    if let Some(err) = err_msg {
        st.consent_key_error = err;
        st.consent_validated_key = None;
    } else if let Some(info) = validated {
        st.consent_key_raw = info.armored_public_key.clone();
        st.consent_validated_key = Some(info);
        st.consent_key_error.clear();
    } else {
        st.consent_key_error = "公钥校验未通过".to_owned();
        st.consent_validated_key = None;
    }
    cx.notify();
}

/// 生成标准 RFC3339 UTC 时间戳（`YYYY-MM-DDTHH:MM:SSZ`），零外部时间 crate 依赖。
pub(super) fn now_rfc3339_utc() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    format_unix_rfc3339(secs)
}

fn format_unix_rfc3339(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let sec_of_day = unix_secs.rem_euclid(86_400);
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let second = sec_of_day % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::format_unix_rfc3339;

    #[test]
    fn rfc3339_formats_epoch_and_known_utc_dates() {
        assert_eq!(format_unix_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_rfc3339(1_709_208_000), "2024-02-29T12:00:00Z");
        assert_eq!(format_unix_rfc3339(1_798_761_600), "2027-01-01T00:00:00Z");
    }
}

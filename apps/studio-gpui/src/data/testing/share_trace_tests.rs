//! 分享卡片纯 Rust SVG + `resvg` 2× PNG 光栅化 + 落盘校验 与 OpenPGP Trace 校验单元测试。

use std::fs;
use std::path::PathBuf;

use crate::data::rpc::trace::{prepare_trace_dir_path, validate_and_build_trace_patch};
use crate::data::{
    DailyPoint, HourlyPoint, MAX_TRACE_BLOCKED_KEYWORDS, MAX_TRACE_PUBLIC_KEY_BYTES,
    ModelStatsRow, PNG_MAGIC, SchemeStatsRow, ShareCardAspect, ShareCardOptions, ShareCardTheme,
    SourceBreakdown, StatsOverview, StatsReport, TRACE_CONSENT_MANIFEST_VERSION,
    TraceCaptureConfigPatch, build_share_card_svg, format_fingerprint_grouped,
    format_readable_model_name, gpg_batch_decrypt_command, mask_keyword,
    rasterize_share_card_png, sanitize_signature, share_card_filename, validate_blocked_keywords,
    validate_public_key_bytes, validate_share_card_payload, write_unique_share_card,
};
use crate::platform::resolve_share_card_dir_with;

fn sample_report(tab_cycles: u64) -> StatsReport {
    StatsReport {
        range: "7d".to_owned(),
        overview: StatsOverview {
            commits_total: 420,
            chars_total: 12_345,
            cpm: 58.4,
            peak_cpm: 102.3,
            avg_code_length: 2.04,
            backspace_rate_pct: 4.2,
            top1_hit_rate_pct: 91.5,
            neural_assist_rate_pct: 96.8,
            predict_calls: 2_600,
            cache_hit_rate_pct: 42.6,
            p50_latency_ms: 6.8,
            p95_latency_ms: 14.2,
            beam_pruned_pct: 37.5,
            tab_cycles_total: tab_cycles,
            tab_rescues_total: tab_cycles.saturating_sub(2),
            tab_rescue_rate_pct: 80.0,
            active_days: 15,
            streak_days: 7,
            ..StatsOverview::default()
        },
        sources: SourceBreakdown {
            otoha_top1: 310,
            otoha_alt: 35,
            otoha_word: 25,
            user_phrase: 20,
            utility: 10,
            rime_fallback: 20,
        },
        daily: vec![
            DailyPoint { day: "2027-01-01".into(), chars: 5_600, commits: 190, cpm: 56.0, top1_hit_rate_pct: 90.0, avg_latency_ms: 7.0 },
            DailyPoint { day: "2027-01-02".into(), chars: 6_745, commits: 230, cpm: 60.5, top1_hit_rate_pct: 92.8, avg_latency_ms: 6.6 },
        ],
        hourly: (0..24)
            .map(|h| HourlyPoint { hour: h, chars: if h == 20 { 3200 } else { 200 }, commits: 10 })
            .collect(),
        models: vec![ModelStatsRow {
            model_id: "otoha-v2.1-flash-1230-w4dec-i8".into(),
            chars: 12_345,
            ..ModelStatsRow::default()
        }],
        schemes: vec![SchemeStatsRow {
            scheme: "otoha_double_pinyin_flypy".into(),
            chars: 12_345,
            ..SchemeStatsRow::default()
        }],
        ..StatsReport::default()
    }
}

fn png_ihdr_dimensions(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(PNG_MAGIC) && png.len() >= 24);
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    (w, h)
}

#[test]
fn share_card_svg_and_2x_png_generation_and_safe_save() {
    assert_eq!(format_readable_model_name("otoha-v2.1-flash-1230-w4dec-i8"), "Otoha V2.1 Flash 1230");
    assert_eq!(format_readable_model_name("otoha-20261202y-q4"), "Otoha-1202y");
    assert_eq!(sanitize_signature("  A\nB\t<tag>  "), "A B <tag>");

    // 第 4 格 KPI 条件切换：tab_cycles_total >= 5 显示 Tab 整句救回，否则缓存命中率。
    let rep_tab = sample_report(10);
    let opts_land = ShareCardOptions {
        theme: ShareCardTheme::Dark,
        aspect: ShareCardAspect::Landscape,
        show_scheme: true,
        show_model: true,
        show_signature: true,
        signature: "Sakura & <Dev>".into(),
        app_version: "0.5.0".into(),
    };
    let svg_land = build_share_card_svg(&rep_tab, &opts_land);
    assert!(svg_land.starts_with("<svg"));
    assert!(svg_land.contains(r#"width="1200" height="675""#));
    assert!(svg_land.contains("Tab 整句救回"));
    assert!(svg_land.contains("小鹤双拼 · Otoha V2.1 Flash 1230"));
    assert!(svg_land.contains("Sakura &amp; &lt;Dev&gt;"));

    let rep_cache = sample_report(2);
    let opts_port = ShareCardOptions {
        theme: ShareCardTheme::Light,
        aspect: ShareCardAspect::Portrait,
        ..opts_land.clone()
    };
    let svg_port = build_share_card_svg(&rep_cache, &opts_port);
    assert!(svg_port.contains(r#"width="900" height="1200""#));
    assert!(svg_port.contains("缓存命中率"));
    assert!(svg_port.contains("上屏来源构成"));

    // 真实 2× resvg PNG 光栅化校验尺寸与 PNG 魔数！
    let png_2x_land = rasterize_share_card_png(&svg_land, 2.0).expect("landscape 2x png");
    assert_eq!(png_ihdr_dimensions(&png_2x_land), (2400, 1350));

    let png_2x_port = rasterize_share_card_png(&svg_port, 2.0).expect("portrait 2x png");
    assert_eq!(png_ihdr_dimensions(&png_2x_port), (1800, 2400));

    // 文件名、魔数校验与防覆盖落盘。
    let fname = share_card_filename("7d", ShareCardAspect::Landscape, "png");
    assert!(fname.starts_with("otoha-stats-7d-16x9-") && fname.ends_with(".png"));
    assert!(validate_share_card_payload("../evil.png", &png_2x_land).is_err());
    assert!(validate_share_card_payload("bad.png", b"not-a-png").is_err());
    assert!(validate_share_card_payload("bad.svg", b"<html></html>").is_err());

    let tmp_dir = std::env::temp_dir().join(format!("otoha-share-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    let p1 = write_unique_share_card(&tmp_dir, &fname, &png_2x_land).unwrap();
    let p2 = write_unique_share_card(&tmp_dir, &fname, &png_2x_land).unwrap();
    assert_ne!(p1, p2);
    assert!(p2.file_name().unwrap().to_str().unwrap().contains("-2.png"));

    // XDG 目录解析校验。
    let xdg_dir = tmp_dir.join("xdg_cfg");
    fs::create_dir_all(&xdg_dir).unwrap();
    fs::write(xdg_dir.join("user-dirs.dirs"), "XDG_PICTURES_DIR=\"$HOME/MyPics\"\n").unwrap();
    let resolved = resolve_share_card_dir_with(Some(&tmp_dir), Some(&xdg_dir), None).unwrap();
    assert_eq!(resolved, tmp_dir.join("MyPics/Otoha"));
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn trace_key_keywords_patch_and_symlink_dir_validation_work() {
    assert!(validate_public_key_bytes(b"").is_err());
    assert!(validate_public_key_bytes(&vec![b'A'; MAX_TRACE_PUBLIC_KEY_BYTES + 1]).is_err());
    assert!(validate_public_key_bytes(&[0xFF, 0xFE]).is_err());
    assert!(
        validate_public_key_bytes(b"-----BEGIN PGP PRIVATE KEY BLOCK-----\nabc\n-----END PGP PRIVATE KEY BLOCK-----")
            .is_err()
    );
    let pub_key = "-----BEGIN PGP PUBLIC KEY BLOCK-----\nTESTKEY\n-----END PGP PUBLIC KEY BLOCK-----";
    assert_eq!(validate_public_key_bytes(pub_key.as_bytes()).unwrap(), pub_key);

    // 敏感词去重、128B 限制、控制字符拦截与 256 条上限。
    let deduped = validate_blocked_keywords(&["Secret".into(), "  secret ".into(), "密码".into(), "".into()]).unwrap();
    assert_eq!(deduped, vec!["Secret", "密码"]);
    assert!(validate_blocked_keywords(&["line1\nline2".into()]).is_err());
    assert!(validate_blocked_keywords(&["a".repeat(129)]).is_err());
    let over: Vec<String> = (0..=MAX_TRACE_BLOCKED_KEYWORDS).map(|i| format!("kw-{i}")).collect();
    assert!(validate_blocked_keywords(&over).is_err());

    // 开启必须携带 4 字段。
    let missing_consent = TraceCaptureConfigPatch {
        enabled: Some(true),
        recipient_public_key: Some(pub_key.to_owned()),
        ..Default::default()
    };
    assert!(validate_and_build_trace_patch(&missing_consent).is_err());

    let valid_enable = TraceCaptureConfigPatch {
        enabled: Some(true),
        recipient_public_key: Some(pub_key.to_owned()),
        consented_at: Some(Some("2027-01-02T10:00:00Z".to_owned())),
        consent_manifest_version: Some(TRACE_CONSENT_MANIFEST_VERSION),
        max_disk_mib: Some(99999),
        ..Default::default()
    };
    let normalized = validate_and_build_trace_patch(&valid_enable).unwrap();
    assert_eq!(normalized.max_disk_mib, Some(4096));

    // 指纹分组、掩码与解密命令。
    assert_eq!(format_fingerprint_grouped("abcd1234ef56"), "ABCD 1234 EF56");
    assert_eq!(mask_keyword("a"), "••");
    assert_eq!(mask_keyword("ab"), "••");
    assert_eq!(mask_keyword("secret123456"), "s••••••6");
    assert!(gpg_batch_decrypt_command("/tmp/traces").contains("gpg --quiet --decrypt"));

    // 符号链接目录拒绝 + 0o700 权限校验。
    let base = std::env::temp_dir().join(format!("otoha-trace-dir-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let real_dir = base.join("real");
    let created = prepare_trace_dir_path(real_dir.to_str().unwrap()).unwrap();
    assert_eq!(created, PathBuf::from(&real_dir));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let mode = fs::metadata(&created).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let link = base.join("link");
        symlink(&real_dir, &link).unwrap();
        assert!(prepare_trace_dir_path(link.to_str().unwrap()).is_err());
    }
    let _ = fs::remove_dir_all(&base);
}

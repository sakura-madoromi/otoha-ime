//! 双拼方案、键帽图谱与自定义双拼模板导入/校验辅助模型。
//!
//! 从 `data::models::config` 拆出以保持每个模块精炼（≤ 350 行），
//! 并通过 `data::models::config` 与 `data::models` 重导出保持 100% 向后兼容。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 单个双拼键帽的声母与韵母映射元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCapMeta {
    /// 按键字符（小写 `a`–`z` 或 `;`）。
    pub key: String,
    /// 对应的声母（空字符串表示无独立声母映射）。
    pub initial: String,
    /// 对应的韵母列表（如 `["iu"]`、`["ang"]`）。
    pub finals: Vec<String>,
}

/// 输入方案展示摘要（全拼或双拼）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemeSummary {
    /// 方案唯一标识。
    pub id: String,
    /// 中文展示名称。
    pub name: String,
    /// `"full_pinyin"` 或 `"double_pinyin"`。
    pub kind: String,
    /// 方案简明说明。
    pub description: String,
    /// 是否使用分号 `;` 参与韵母编码。
    pub uses_semicolon: bool,
    /// 零声母规则说明。
    pub zero_initial_hint: String,
    /// 双拼键帽映射表（全拼为空）。
    pub keymap: Vec<KeyCapMeta>,
}

/// 完整自定义双拼键位定义（镜像 `otoha_protocol::types::DoublePinyinDef`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomKeymapSummary {
    /// 方案标识（固定 `"custom"`）。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 描述文案。
    pub description: String,
    /// 零声母规则：`"flypy_zrm"` / `"o_or_self_prefix"` / `"fixed_o"`。
    pub zero_initial_mode: String,
    /// `sh` 声母键（单字符小写 ASCII）。
    pub sh_key: String,
    /// `ch` 声母键（单字符小写 ASCII）。
    pub ch_key: String,
    /// `zh` 声母键（单字符小写 ASCII）。
    pub zh_key: String,
    /// 韵母到按键列表映射（如 `"ang" -> ["h"]`）。
    pub finals: BTreeMap<String, Vec<String>>,
}

/// 规范化双拼韵母标记：去除首尾空白、转小写并将 `üe` / `ü` 归一为 `ve` / `v`。
pub fn normalize_double_pinyin_final(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .replace("üe", "ve")
        .replace('ü', "v")
}

/// 若 `finals` 中存在 `ve` 且未单独配置 `ue`，则自动将 `ve` 的键位镜像写入 `ue`，
/// 保证 `jue/que/xue/yue` 与 `nve/lve` 均能正常切分。
pub fn mirror_ve_to_ue(finals: &mut BTreeMap<String, Vec<String>>) {
    if let Some(ve_keys) = finals.get("ve").cloned()
        && !ve_keys.is_empty()
        && finals.get("ue").is_none_or(|v| v.is_empty())
    {
        finals.insert("ue".to_owned(), ve_keys);
    }
}

/// 从内置方案键帽图谱构建完整 `CustomKeymapSummary` 模板：
/// - `abc` / `ziguang` -> `"fixed_o"`；
/// - `mspy` / `sogou` / `jiajia` -> `"o_or_self_prefix"`；
/// - 其余 -> `"flypy_zrm"`；
/// - 自动将 `ve` 键位镜像补齐到 `ue`。
pub fn import_keymap_template(scheme: &SchemeSummary) -> CustomKeymapSummary {
    let mut finals: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut sh_key, mut ch_key, mut zh_key) = ("u".to_owned(), "i".to_owned(), "v".to_owned());

    let mut add_final = |fin: String, key: &str| {
        if fin.is_empty() {
            return;
        }
        let entry = finals.entry(fin).or_default();
        if !entry.iter().any(|k| k == key) {
            entry.push(key.to_owned());
        }
    };

    for cap in &scheme.keymap {
        let key = cap.key.to_ascii_lowercase();
        match cap.initial.as_str() {
            "sh" => sh_key = key.clone(),
            "ch" => ch_key = key.clone(),
            "zh" => zh_key = key.clone(),
            _ => {}
        }
        for fin in &cap.finals {
            let norm = normalize_double_pinyin_final(fin);
            if norm.is_empty() {
                continue;
            }
            let is_ve = norm == "ve";
            add_final(norm, &key);
            if is_ve {
                add_final("ue".to_owned(), &key);
            }
        }
    }

    mirror_ve_to_ue(&mut finals);

    let zero_mode = match scheme.id.as_str() {
        "abc" | "ziguang" => "fixed_o",
        "mspy" | "sogou" | "jiajia" => "o_or_self_prefix",
        _ => "flypy_zrm",
    };

    CustomKeymapSummary {
        id: "custom".to_owned(),
        name: format!("{}（自定义改版）", scheme.name),
        description: format!("基于{}修改的个人双拼方案", scheme.name),
        zero_initial_mode: zero_mode.to_owned(),
        sh_key,
        ch_key,
        zh_key,
        finals,
    }
}

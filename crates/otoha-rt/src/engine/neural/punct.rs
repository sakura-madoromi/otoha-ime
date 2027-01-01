//! 自动断句加标点预测器桩模块（预留 `auto_punct_v1`）。
//!
//! 许可证：GPL-3.0-or-later

use crate::package::manifest::{
    OmpManifest, PunctHeadArchSpec, verify_safetensors_component_file,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 自动标点预测头运行配置（对应 `manifest.arch.punct_head`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PunctConfig {
    pub family: String,
    pub hidden: usize,
    pub layers: usize,
    pub heads: usize,
    pub max_chars: usize,
    pub labels: Vec<String>,
}

impl From<&PunctHeadArchSpec> for PunctConfig {
    fn from(spec: &PunctHeadArchSpec) -> Self {
        Self {
            family: spec.family.clone(),
            hidden: spec.hidden,
            layers: spec.layers,
            heads: spec.heads,
            max_chars: spec.max_chars,
            labels: spec.labels.clone(),
        }
    }
}

/// 自动标点预测结果结构（预留给未来神经标点推理输出）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PunctPrediction {
    pub text: String,
    pub confidence: f32,
    pub boundary_labels: Vec<String>,
}

/// 基于可选 SafeTensors 标点权重组件（`components.punct_weights`）的自动断句标点预测器。
///
/// 当前版本仅完成清单校验、权重路径绑定与接口预留，神经前向推理待标点模型训练就绪后接入。
#[derive(Debug, Clone)]
pub struct PunctuationPredictor {
    config: Option<PunctConfig>,
    weights_path: Option<PathBuf>,
    weights_sha256: Option<String>,
    weights_size_bytes: Option<u64>,
    feature_enabled: bool,
    // TODO(auto-punct-v1): 接入 SafeTensors 标点权重加载后，在推理引擎就绪时置为 true。
    ready: bool,
}

impl Default for PunctuationPredictor {
    fn default() -> Self {
        Self::unavailable()
    }
}

impl PunctuationPredictor {
    /// 构造不可用占位实例（当模型包未声明 `auto_punct_v1` 或编译期关闭 `auto-punct` 特性时使用）。
    pub fn unavailable() -> Self {
        Self {
            config: None,
            weights_path: None,
            weights_sha256: None,
            weights_size_bytes: None,
            feature_enabled: cfg!(feature = "auto-punct"),
            ready: false,
        }
    }

    /// 从已完成解析的 OMP v2.0 模型包目录与清单构建标点预测器入口。
    ///
    /// 若清单未完整声明 `auto_punct_v1`（`optional_capabilities`/`required_capabilities` +
    /// `components.punct_weights` + `arch.punct_head`）或编译期未启用 `auto-punct` 特性，
    /// 则返回不可用占位实例而不报错。
    pub fn from_package_manifest(pack_dir: &Path, manifest: &OmpManifest) -> Result<Self> {
        if !cfg!(feature = "auto-punct") || !manifest.supports_auto_punct() {
            return Ok(Self::unavailable());
        }
        let Some(ref pw_spec) = manifest.components.punct_weights else {
            return Ok(Self::unavailable());
        };
        let Some(head_spec) = manifest.arch.as_ref().and_then(|a| a.punct_head.as_ref()) else {
            return Ok(Self::unavailable());
        };
        let verified_path =
            verify_safetensors_component_file(pack_dir, pw_spec, "components.punct_weights")?;

        // TODO(auto-punct-v1): 从 verified_path 加载 SafeTensors 张量（punct.safetensors）
        // 并按 head_spec.family（"hanzi_biconv_attn_v1" / "decoder_hidden_bi_v1"）初始化纯 Rust SIMD 推理器。
        Ok(Self {
            config: Some(PunctConfig::from(head_spec)),
            weights_path: Some(verified_path),
            weights_sha256: Some(pw_spec.sha256.clone()),
            weights_size_bytes: Some(pw_spec.size_bytes),
            feature_enabled: cfg!(feature = "auto-punct"),
            ready: false,
        })
    }

    /// 直接从 SafeTensors 权重路径与配置构造预测器入口（供未来独立加载与测试使用）。
    pub fn from_safetensors_path(path: impl Into<PathBuf>, config: PunctConfig) -> Result<Self> {
        let path = path.into();
        if !cfg!(feature = "auto-punct") {
            return Ok(Self::unavailable());
        }
        // TODO(auto-punct-v1): 校验并加载 SafeTensors 权重文件后启用推理。
        Ok(Self {
            config: Some(config),
            weights_path: Some(path),
            weights_sha256: None,
            weights_size_bytes: None,
            feature_enabled: true,
            ready: false,
        })
    }

    /// 返回绑定并通过校验的 `punct.safetensors` 路径（若存在）。
    pub fn weights_path(&self) -> Option<&Path> {
        self.weights_path.as_deref()
    }

    /// 返回已绑定的 `punct_weights` SHA-256（仅从清单加载时填充）。
    pub fn weights_sha256(&self) -> Option<&str> {
        self.weights_sha256.as_deref()
    }

    /// 返回已绑定的 `punct_weights` 文件体积（字节）。
    pub fn weights_size_bytes(&self) -> Option<u64> {
        self.weights_size_bytes
    }

    /// 返回标点预测头配置（若已绑定）。
    pub fn config(&self) -> Option<&PunctConfig> {
        self.config.as_ref()
    }

    /// 是否已绑定有效的权重路径与头部配置（用于诊断预留槽位状态）。
    pub fn has_weights_slot(&self) -> bool {
        self.weights_path.is_some() && self.config.is_some()
    }

    /// 当前自动标点神经推理器是否实际可用。
    ///
    /// 在 `TODO(auto-punct-v1)` 神经推理落地前固定返回 `false`。
    pub fn is_available(&self) -> bool {
        self.feature_enabled && self.ready && self.weights_path.is_some()
    }

    /// 对无标点汉字文本执行自动断句加标点预测。
    ///
    /// TODO(auto-punct-v1): 接入 SafeTensors 前向推理后返回加标点结果；当前固定返回 `None`。
    pub fn predict(&self, _text: &str) -> Option<String> {
        if !self.is_available() {
            return None;
        }
        // TODO(auto-punct-v1): 运行 hanzi_biconv_attn_v1 / decoder_hidden_bi_v1 推理并插入标点。
        None
    }

    /// 返回带置信度与逐字边界标签的预测结果（预留扩展接口）。
    ///
    /// TODO(auto-punct-v1): 接入推理后返回详细预测结果；当前固定返回 `None`。
    pub fn predict_detailed(&self, _text: &str) -> Option<PunctPrediction> {
        if !self.is_available() {
            return None;
        }
        // TODO(auto-punct-v1): 返回逐字标点边界标签与整体置信度。
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::manifest::{CAP_AUTO_PUNCT_V1, read_and_verify_manifest};
    use sha2::{Digest, Sha256};
    use std::fs;

    fn make_pack(with_punct: bool) -> (PathBuf, OmpManifest) {
        let dir = std::env::temp_dir().join(format!("otoha-punct-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let mut manifest = serde_json::json!({
            "spec_version": "2.0",
            "package_kind": "model",
            "min_runtime_version": "0.5.0-rc.1",
            "required_capabilities": ["omp_v2_safetensors", "olex_v1"],
            "syllable_scheme": "otoha_pinyin_v1",
            "metadata": {
                "model_id": "otoha-punct-stub-test",
                "display_name": "Punct Stub Test",
                "license": "Apache-2.0"
            },
            "checkpoint_sha256": "0".repeat(64),
            "components": {
                "neural_license": "Apache-2.0",
                "weights": {
                    "path": "weights.safetensors",
                    "sha256": "1".repeat(64),
                    "size_bytes": 16,
                    "format": "safetensors"
                }
            },
            "lexicon": {
                "path": "lexicon.olex",
                "sha256": "4".repeat(64),
                "size_bytes": 64,
                "olex_version": 1,
                "required_sections": [1, 2, 3, 4, 7],
                "syllable_normalization": "otoha_pinyin_v1",
                "license": "GPL-3.0-or-later"
            },
            "arch": {
                "family": "otoha_seq2seq_v2",
                "hidden": 64,
                "vocab_size": 16,
                "syllable_vocab_size": 4,
                "max_length": 32,
                "encoder": { "layers": 2, "heads": 4, "ffn_dim": 128 },
                "decoder": { "layers": 2, "heads": 4, "ffn_dim": 128, "engram_layer": -1 }
            },
            "config": null,
            "engram": null,
            "tokens": vec!["<pad>"; 16],
            "syllables": vec!["<pad>", "<eos>", "ni", "hao"],
            "legal": { "2": [4], "3": [5] }
        });

        if with_punct {
            let bytes = b"PUNCT_STUB_SAFETENSORS_HEADER_OK";
            let sha = format!("{:x}", Sha256::digest(bytes));
            fs::write(dir.join("punct.safetensors"), bytes).unwrap();
            manifest["optional_capabilities"] = serde_json::json!([CAP_AUTO_PUNCT_V1]);
            manifest["components"]["punct_weights"] = serde_json::json!({
                "path": "punct.safetensors",
                "sha256": sha,
                "size_bytes": bytes.len(),
                "format": "safetensors"
            });
            manifest["arch"]["punct_head"] = serde_json::json!({
                "family": "hanzi_biconv_attn_v1",
                "hidden": 128,
                "layers": 2,
                "heads": 4,
                "max_chars": 128,
                "labels": ["NONE", "，", "。", "？"]
            });
        }

        let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        let m_sha = format!("{:x}", Sha256::digest(&m_bytes));
        fs::write(dir.join("manifest.json"), &m_bytes).unwrap();
        fs::write(
            dir.join("COMPLETE"),
            format!("spec=omp/2.0\nmanifest_sha256={m_sha}\n"),
        )
        .unwrap();

        let parsed = read_and_verify_manifest(&dir).unwrap();
        (dir, parsed)
    }

    #[test]
    fn unavailable_when_manifest_lacks_auto_punct() {
        let (dir, m) = make_pack(false);
        let pred = PunctuationPredictor::from_package_manifest(&dir, &m).unwrap();
        assert!(!pred.has_weights_slot());
        assert!(!pred.is_available());
        assert_eq!(pred.weights_path(), None);
        assert_eq!(pred.predict("你好世界"), None);
        assert_eq!(pred.predict_detailed("你好世界"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn binds_verified_weights_slot_and_returns_none_until_implemented() {
        let (dir, m) = make_pack(true);
        let pred = PunctuationPredictor::from_package_manifest(&dir, &m).unwrap();
        if cfg!(feature = "auto-punct") {
            assert!(pred.has_weights_slot());
            assert_eq!(pred.weights_path(), Some(dir.join("punct.safetensors").as_path()));
            assert_eq!(
                pred.config().map(|c| c.family.as_str()),
                Some("hanzi_biconv_attn_v1")
            );
            assert!(pred.weights_sha256().is_some());
            assert_eq!(pred.weights_size_bytes(), Some(32));
        } else {
            assert!(!pred.has_weights_slot());
        }
        assert!(!pred.is_available());
        assert_eq!(pred.predict("今天天气真不错"), None);
        assert_eq!(pred.predict_detailed("今天天气真不错"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn safetensors_path_entry_point_constructs_stub() {
        let cfg = PunctConfig {
            family: "decoder_hidden_bi_v1".into(),
            hidden: 64,
            layers: 1,
            heads: 4,
            max_chars: 64,
            labels: vec!["NONE".into(), "，".into(), "。".into()],
        };
        let pred = PunctuationPredictor::from_safetensors_path("punct.safetensors", cfg).unwrap();
        assert_eq!(pred.has_weights_slot(), cfg!(feature = "auto-punct"));
        assert!(!pred.is_available());
        assert_eq!(pred.predict("测试文本"), None);
    }
}

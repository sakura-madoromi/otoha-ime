// Otoha 跨前端共享协议常量、实时配置镜像、UTF-8 辅助函数与候选来源归类。
//
// 许可证：GPL-3.0-or-later
#pragma once

#include "otoha_session.h"

#include <cstddef>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <unordered_set>

#if __has_include(<nlohmann/json.hpp>)
#include <nlohmann/json.hpp>
#else
#include <json.hpp>
#endif

namespace otoha {

/// 离线 / 繁忙 / 无模型待机只读提示常量（Fcitx5 与 Rime 前端保持一致文案与类型标识）。
inline constexpr const char* kOfflineLabel = "OtohaRuntime 离线";
inline constexpr const char* kOfflineComment = "按 Enter 直出英文";
inline constexpr const char* kOfflineType = "otoha_offline";
inline constexpr const char* kBusyLabel = "OtohaRuntime 响应繁忙";
inline constexpr const char* kBusyComment = "按 Enter 直出英文";
inline constexpr const char* kBusyType = "otoha_busy";
inline constexpr const char* kNoModelLabel = "Otoha 未安装模型包";
inline constexpr const char* kNoModelComment = "请在 Otoha Studio 导入 .omp 模型包（按 Enter 直出英文）";
inline constexpr const char* kNoModelType = "otoha_no_model";

/// 起句前低频配置补查间隔（统一为 500 ms，避免连续输入高频多做一次 IPC 往返）。
inline constexpr uint64_t kConfigPollIntervalUs = 500000ULL;
/// 切入应用后认定为「强纠偏」主动切换中英文的时间窗口（5 秒）。
inline constexpr uint64_t kEarlyAppModeSwitchWindowUs = 5ULL * 1000000ULL;

/// 与 otoha-runtime 保持热同步的运行时配置镜像。
struct LiveConfig {
  std::string input_scheme = "full_pinyin";
  bool scheme_uses_semicolon = false;
  std::string sentence_cycle_key = "tab";
  int sentence_cycle_hint_delay_ms = 400;
  bool punct_auto_commit = true;
  std::unordered_set<std::string> punct_auto_commit_keys = {",", ".", ";", ":",
                                                            "!", "?", "\\", "^"};
  bool smart_number_punct = true;
  uint8_t brace_punct_mode = OTOHA_BRACE_PUNCT_CORNER;
  bool comma_period_paging = false;
  bool select_char_brackets = true;
  int candidate_page_size = 7;
  bool adaptive_candidate_count = true;
  int tab_beam_width = 10;
  bool candidate_underline = true;
  // 二维多粒度词组修订矩阵与自动标点预留配置（与 RuntimeConfig 热同步）
  bool chunk_grid_enabled = true;
  std::string chunk_grid_trigger_key = "ctrl_down";
  std::string chunk_repredict_mode = "lock_left_auto";
  float chunk_low_margin_threshold = 0.35f;
  // TODO(auto-punct-v1): 自动断句加标点上屏预留开关、热键与模型能力位
  bool auto_punct_enabled = false;
  std::string auto_punct_commit_key = "ctrl_enter";
  bool auto_punct_ghost_preview = true;
  bool model_supports_auto_punct = false;
  bool tools_calculator = true;
  bool tools_unicode = true;
  bool stats_enabled = true;
  bool learning_enabled = true;
  bool context_disambiguation_enabled = true;
  bool privacy_mode = false;
  bool trace_capture_active = false;
  bool auto_app_mode_enabled = true;
  std::unordered_map<std::string, std::string> app_mode_overrides;
  std::unordered_set<std::string> excluded_apps;
  std::unordered_set<std::string> stats_excluded_apps;

  bool is_app_excluded(const std::string& app) const;
  bool is_stats_excluded(const std::string& app) const;
  std::string lookup_app_mode_override(const std::string& app) const;
};

/// 将 `otoha_ctx_store_read_last_trace` 输出序列化为 `ComposeRequest.trace_context` JSON 对象。
nlohmann::json build_trace_context_json(const OtohaContextTraceOut& tr,
                                        const std::string* host_right = nullptr);

/// 跨平台应用标识归一化匹配（忽略 ASCII 大小写，兼容 `.exe` 后缀与 macOS Bundle ID 末尾段）。
bool app_id_matches(const std::string& rule, const std::string& app);

/// 判断候选类型是否为离线或无模型只读提示。
bool is_readonly_notice_type(const std::string& type);

/// 统计 UTF-8 字符串中的 Unicode 码点个数。
size_t utf8_count(const std::string& s);

/// 提取 UTF-8 字符串的首个完整字符（用于 `[` 以词定字）。
std::string utf8_first_char(const std::string& s);

/// 提取 UTF-8 字符串的最后一个完整字符（用于 `]` 以词定字）。
std::string utf8_last_char(const std::string& s);

/// 判断 UTF-8 字符串是否包含任意 CJK 汉字。
bool has_any_hanzi(const std::string& s);

/// 判断候选来源是否属于神经整句/拆词预测。
bool is_otoha_neural_source(const std::string& src);

/// 判断字符是否属于 `=` 计算器/工具模式合法输入字符。
bool is_calc_char(int ch);

/// 判断当前 `=` 前缀串是否命中分类符号快选面板（如 `=fh`、`=sx`、`=help`）。
bool is_eq_symbol_panel(const std::string& raw);

/// 判断字符是否属于 `u+` Unicode 码位合法十六进制字符。
bool is_hex_char(int ch);

/// 归一化整句轮换键名（仅允许 `tab` / `grave` / `off`）。
std::string normalize_cycle_key(const std::string& raw);

/// 返回输入方案 ID 对应的简体中文展示名称。
std::string scheme_display_name(const std::string& id);

/// 将 `otoha-runtime` 下发的 JSON 配置对象原地合入 `LiveConfig` 并更新版本号。
void apply_config_json(LiveConfig& cfg, uint64_t* config_version, const nlohmann::json& c,
                       uint64_t ver);

/// 将 `LiveConfig` 中的二维矩阵与自动标点预留字段转换为 `OtohaMatrixConfig`。
OtohaMatrixConfig to_matrix_config(const LiveConfig& cfg);

/// 向 `ComposeRequest` JSON 追加 `want_matrix` 与 `pinned_spans`（从 `otoha-session` 读取）。
void append_matrix_compose_request_fields(nlohmann::json& msg, const OtohaSessionFsm* fsm);

/// 解析 `ComposeResult.matrix` JSON 并写入 `otoha-session`（零化临时明文缓冲）。
/// 返回 `true` 表示响应包含有效矩阵对象并已成功应用。
bool apply_matrix_payload_json(OtohaSessionFsm* fsm, const nlohmann::json& res);

/// TODO(auto-punct-v1): 解析可选 `punctuated_text` 字段并写入指定下标候选。
bool apply_candidate_punctuated_text_json(OtohaSessionFsm* fsm, size_t idx,
                                          const nlohmann::json& item);

/// 向 `CommitStatsEvent` JSON 追加零明文统计标志 `chunk_grid_used` 与 `auto_punct_commit`。
void append_commit_flags_stats_json(nlohmann::json& ev, const OtohaSessionFsm* fsm);

}  // namespace otoha

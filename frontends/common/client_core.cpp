// Otoha 跨前端共享协议常量、实时配置镜像与 UTF-8 辅助函数实现（核心规则委托 otoha-session）。
//
// 许可证：GPL-3.0-or-later

#include "client_core.h"

#include "ipc_client.h"
#include "otoha_session.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <vector>

namespace otoha {

bool is_readonly_notice_type(const std::string& type) {
  return otoha_is_readonly_notice_type(type.data(), type.size());
}

size_t utf8_count(const std::string& s) {
  return otoha_utf8_count(s.data(), s.size());
}

std::string utf8_first_char(const std::string& s) {
  if (s.empty()) return {};
  char buf[8];
  const size_t n = otoha_utf8_first_char(s.data(), s.size(), buf, sizeof(buf));
  return std::string(buf, n);
}

std::string utf8_last_char(const std::string& s) {
  if (s.empty()) return {};
  char buf[8];
  const size_t n = otoha_utf8_last_char(s.data(), s.size(), buf, sizeof(buf));
  return std::string(buf, n);
}

bool has_any_hanzi(const std::string& s) {
  return otoha_has_any_hanzi(s.data(), s.size());
}

bool is_otoha_neural_source(const std::string& src) {
  return otoha_is_neural_source(src.data(), src.size());
}

bool is_calc_char(int ch) {
  return otoha_is_calc_char(static_cast<int32_t>(ch));
}

bool is_eq_symbol_panel(const std::string& raw) {
  return otoha_is_eq_symbol_panel(raw.data(), raw.size());
}

bool is_hex_char(int ch) {
  return otoha_is_hex_char(static_cast<int32_t>(ch));
}

std::string normalize_cycle_key(const std::string& raw) {
  const char* res = otoha_normalize_cycle_key(raw.data(), raw.size());
  return res ? std::string(res) : std::string("tab");
}

std::string scheme_display_name(const std::string& id) {
  const char* name = otoha_scheme_display_name(id.data(), id.size());
  return name ? std::string(name) : id;
}

bool app_id_matches(const std::string& rule, const std::string& app) {
  return otoha_app_id_matches(rule.data(), rule.size(), app.data(), app.size());
}

namespace {

bool get_bool_or(const nlohmann::json& obj, const char* key, bool fallback) {
  auto it = obj.find(key);
  if (it != obj.end() && it->is_boolean()) return it->get<bool>();
  return fallback;
}

bool try_get_size(const nlohmann::json& v, size_t& out) {
  if (v.is_number_unsigned()) {
    out = v.get<size_t>();
    return true;
  }
  if (v.is_number_integer()) {
    const int64_t iv = v.get<int64_t>();
    if (iv >= 0) {
      out = static_cast<size_t>(iv);
      return true;
    }
  }
  return false;
}

size_t get_size_or(const nlohmann::json& obj, const char* key, size_t fallback) {
  auto it = obj.find(key);
  size_t out = fallback;
  if (it != obj.end() && try_get_size(*it, out)) return out;
  return fallback;
}

float get_float_or(const nlohmann::json& obj, const char* key, float fallback) {
  auto it = obj.find(key);
  if (it != obj.end() && it->is_number()) {
    const float v = it->get<float>();
    if (std::isfinite(v)) return v;
  }
  return fallback;
}

std::string get_string_or(const nlohmann::json& obj, const char* key,
                          const std::string& fallback = {}) {
  auto it = obj.find(key);
  if (it != obj.end() && it->is_string()) return it->get<std::string>();
  return fallback;
}

std::string trim_ascii(const std::string& s) {
  size_t l = 0;
  while (l < s.size() && std::isspace(static_cast<unsigned char>(s[l]))) ++l;
  size_t r = s.size();
  while (r > l && std::isspace(static_cast<unsigned char>(s[r - 1]))) --r;
  return s.substr(l, r - l);
}

}  // namespace

bool LiveConfig::is_app_excluded(const std::string& app) const {
  for (const auto& rule : excluded_apps) {
    if (app_id_matches(rule, app)) return true;
  }
  return false;
}

bool LiveConfig::is_stats_excluded(const std::string& app) const {
  if (is_app_excluded(app)) return true;
  for (const auto& rule : stats_excluded_apps) {
    if (app_id_matches(rule, app)) return true;
  }
  return false;
}

nlohmann::json build_trace_context_json(const OtohaContextTraceOut& tr,
                                        const std::string* host_right) {
  nlohmann::json j = {
      {"has_host_surrounding", tr.has_host_param},
      {"ring_history_before", std::string(tr.ring_history_before, tr.ring_history_before_len)},
      {"ring_draft_before", std::string(tr.ring_draft_before, tr.ring_draft_before_len)},
      {"ring_history_after", std::string(tr.ring_history_after, tr.ring_history_after_len)},
      {"ring_draft_after", std::string(tr.ring_draft_after, tr.ring_draft_after_len)},
      {"draft_state_before", otoha_draft_state_name(tr.draft_state_before)},
      {"draft_state_after", otoha_draft_state_name(tr.draft_state_after)},
      {"arbitration_rule", otoha_arbitration_rule_name(tr.arbitration_rule)},
      {"host_ever_echoed", tr.host_ever_echoed},
      {"bs_streak", tr.bs_streak},
      {"miss_streak", tr.miss_streak},
  };
  if (tr.has_host_param) {
    j["host_surrounding_left"] = std::string(tr.host_surrounding_raw, tr.host_surrounding_len);
  }
  if (host_right && !host_right->empty()) {
    j["host_surrounding_right"] = *host_right;
  }
  return j;
}

std::string LiveConfig::lookup_app_mode_override(const std::string& app) const {
  auto exact = app_mode_overrides.find(app);
  if (exact != app_mode_overrides.end()) return exact->second;
  for (const auto& kv : app_mode_overrides) {
    if (app_id_matches(kv.first, app)) return kv.second;
  }
  return {};
}

void apply_config_json(LiveConfig& cfg, uint64_t* config_version, const nlohmann::json& c,
                       uint64_t ver) {
  if (!c.is_object()) return;
  if (c.contains("input_scheme") && c["input_scheme"].is_string()) {
    cfg.input_scheme = c["input_scheme"].get<std::string>();
  }
  cfg.scheme_uses_semicolon =
      get_bool_or(c, "scheme_uses_semicolon", cfg.scheme_uses_semicolon);
  if (c.contains("sentence_cycle_key") && c["sentence_cycle_key"].is_string()) {
    cfg.sentence_cycle_key = normalize_cycle_key(c["sentence_cycle_key"].get<std::string>());
  }
  if (c.contains("sentence_cycle_hint_delay_ms") &&
      c["sentence_cycle_hint_delay_ms"].is_number_integer()) {
    const int64_t v = c["sentence_cycle_hint_delay_ms"].get<int64_t>();
    cfg.sentence_cycle_hint_delay_ms = static_cast<int>(std::clamp<int64_t>(v, 0, 2000));
  }
  cfg.punct_auto_commit = get_bool_or(c, "punct_auto_commit", cfg.punct_auto_commit);
  if (c.contains("punct_auto_commit_keys") && c["punct_auto_commit_keys"].is_array()) {
    cfg.punct_auto_commit_keys.clear();
    for (const auto& k : c["punct_auto_commit_keys"]) {
      if (k.is_string()) cfg.punct_auto_commit_keys.insert(k.get<std::string>());
    }
  }
  cfg.smart_number_punct = get_bool_or(c, "smart_number_punct", cfg.smart_number_punct);
  if (c.contains("brace_punct_mode") && c["brace_punct_mode"].is_string()) {
    const std::string mode = c["brace_punct_mode"].get<std::string>();
    if (mode == "double_corner") {
      cfg.brace_punct_mode = OTOHA_BRACE_PUNCT_DOUBLE_CORNER;
    } else if (mode == "halfwidth") {
      cfg.brace_punct_mode = OTOHA_BRACE_PUNCT_HALFWIDTH;
    } else {
      cfg.brace_punct_mode = OTOHA_BRACE_PUNCT_CORNER;
    }
  }
  cfg.comma_period_paging = get_bool_or(c, "comma_period_paging", cfg.comma_period_paging);
  cfg.select_char_brackets = get_bool_or(c, "select_char_brackets", cfg.select_char_brackets);
  if (c.contains("candidate_page_size") && c["candidate_page_size"].is_number_integer()) {
    const int64_t v = c["candidate_page_size"].get<int64_t>();
    cfg.candidate_page_size = static_cast<int>(std::clamp<int64_t>(v, 3, 9));
  }
  cfg.adaptive_candidate_count =
      get_bool_or(c, "adaptive_candidate_count", cfg.adaptive_candidate_count);
  if (c.contains("tab_beam_width") && c["tab_beam_width"].is_number_integer()) {
    const int64_t v = c["tab_beam_width"].get<int64_t>();
    cfg.tab_beam_width = static_cast<int>(std::clamp<int64_t>(v, 0, 16));
  }
  cfg.candidate_underline = get_bool_or(c, "candidate_underline", cfg.candidate_underline);
  cfg.chunk_grid_enabled = get_bool_or(c, "chunk_grid_enabled", cfg.chunk_grid_enabled);
  if (c.contains("chunk_grid_trigger_key") && c["chunk_grid_trigger_key"].is_string()) {
    const std::string tk = c["chunk_grid_trigger_key"].get<std::string>();
    if (tk == "ctrl_down" || tk == "tab" || tk == "down" || tk == "shift_tab" || tk == "off") {
      cfg.chunk_grid_trigger_key = tk;
    }
  }
  if (c.contains("chunk_repredict_mode") && c["chunk_repredict_mode"].is_string()) {
    const std::string rm = c["chunk_repredict_mode"].get<std::string>();
    if (rm == "lock_left_auto" || rm == "explicit") {
      cfg.chunk_repredict_mode = rm;
    }
  }
  if (c.contains("chunk_low_margin_threshold") && c["chunk_low_margin_threshold"].is_number()) {
    const float thr = c["chunk_low_margin_threshold"].get<float>();
    if (std::isfinite(thr)) {
      cfg.chunk_low_margin_threshold = std::clamp(thr, 0.0f, 5.0f);
    }
  }
  // TODO(auto-punct-v1): 同步自动标点预留配置与模型能力标识
  cfg.auto_punct_enabled = get_bool_or(c, "auto_punct_enabled", cfg.auto_punct_enabled);
  if (c.contains("auto_punct_commit_key") && c["auto_punct_commit_key"].is_string()) {
    const std::string ak = c["auto_punct_commit_key"].get<std::string>();
    if (ak == "ctrl_enter" || ak == "shift_space" || ak == "off") {
      cfg.auto_punct_commit_key = ak;
    }
  }
  cfg.auto_punct_ghost_preview =
      get_bool_or(c, "auto_punct_ghost_preview", cfg.auto_punct_ghost_preview);
  cfg.model_supports_auto_punct =
      get_bool_or(c, "model_supports_auto_punct", cfg.model_supports_auto_punct);
  if (c.contains("tools_enabled") && c["tools_enabled"].is_object()) {
    const auto& t = c["tools_enabled"];
    const bool calc = get_bool_or(t, "calculator", cfg.tools_calculator);
    const bool conv = get_bool_or(t, "converter", calc);
    const bool sym = get_bool_or(t, "symbols", calc);
    const bool dt = get_bool_or(t, "datetime", calc);
    const bool lun = get_bool_or(t, "lunar", calc);
    const bool rnd = get_bool_or(t, "random", calc);
    cfg.tools_calculator = calc || conv || sym || dt || lun || rnd;
    cfg.tools_unicode = get_bool_or(t, "unicode", cfg.tools_unicode);
  }
  cfg.stats_enabled = get_bool_or(c, "stats_enabled", cfg.stats_enabled);
  cfg.learning_enabled = get_bool_or(c, "learning_enabled", cfg.learning_enabled);
  cfg.context_disambiguation_enabled = get_bool_or(
      c, "context_disambiguation_enabled", cfg.context_disambiguation_enabled);
  cfg.privacy_mode = get_bool_or(c, "privacy_mode", cfg.privacy_mode);
  cfg.trace_capture_active =
      get_bool_or(c, "trace_capture_active", cfg.trace_capture_active) && !cfg.privacy_mode;
  cfg.auto_app_mode_enabled =
      get_bool_or(c, "auto_app_mode_enabled", cfg.auto_app_mode_enabled);
  if (c.contains("app_mode_overrides") && c["app_mode_overrides"].is_object()) {
    cfg.app_mode_overrides.clear();
    for (auto it = c["app_mode_overrides"].begin(); it != c["app_mode_overrides"].end(); ++it) {
      const std::string key = trim_ascii(it.key());
      if (!key.empty() && it.value().is_string()) {
        const std::string mode = it.value().get<std::string>();
        if (mode == "zh" || mode == "en") {
          cfg.app_mode_overrides[key] = mode;
        }
      }
    }
  }
  if (c.contains("excluded_apps") && c["excluded_apps"].is_array()) {
    cfg.excluded_apps.clear();
    for (const auto& a : c["excluded_apps"]) {
      if (a.is_string()) {
        const std::string trimmed = trim_ascii(a.get<std::string>());
        if (!trimmed.empty()) cfg.excluded_apps.insert(trimmed);
      }
    }
  }
  if (c.contains("stats_excluded_apps") && c["stats_excluded_apps"].is_array()) {
    cfg.stats_excluded_apps.clear();
    for (const auto& a : c["stats_excluded_apps"]) {
      if (a.is_string()) {
        const std::string trimmed = trim_ascii(a.get<std::string>());
        if (!trimmed.empty()) cfg.stats_excluded_apps.insert(trimmed);
      }
    }
  }
  if (config_version != nullptr && ver > 0) {
    *config_version = ver;
  }
}

OtohaMatrixConfig to_matrix_config(const LiveConfig& cfg) {
  OtohaMatrixConfig mcfg{};
  mcfg.chunk_grid_enabled = cfg.chunk_grid_enabled;
  if (cfg.chunk_grid_trigger_key == "tab") {
    mcfg.chunk_grid_trigger_key = OTOHA_MATRIX_TRIGGER_TAB;
  } else if (cfg.chunk_grid_trigger_key == "down") {
    mcfg.chunk_grid_trigger_key = OTOHA_MATRIX_TRIGGER_DOWN;
  } else if (cfg.chunk_grid_trigger_key == "shift_tab") {
    mcfg.chunk_grid_trigger_key = OTOHA_MATRIX_TRIGGER_SHIFT_TAB;
  } else if (cfg.chunk_grid_trigger_key == "off") {
    mcfg.chunk_grid_trigger_key = OTOHA_MATRIX_TRIGGER_OFF;
  } else {
    mcfg.chunk_grid_trigger_key = OTOHA_MATRIX_TRIGGER_CTRL_DOWN;
  }
  mcfg.chunk_repredict_mode = (cfg.chunk_repredict_mode == "explicit")
                                  ? OTOHA_MATRIX_REPREDICT_EXPLICIT
                                  : OTOHA_MATRIX_REPREDICT_LOCK_LEFT_AUTO;
  // TODO(auto-punct-v1): 自动标点热键与开关同步（同时受模型能力门控）
  mcfg.auto_punct_enabled = cfg.auto_punct_enabled && cfg.model_supports_auto_punct;
  if (cfg.auto_punct_commit_key == "shift_space") {
    mcfg.auto_punct_commit_key = OTOHA_AUTO_PUNCT_KEY_SHIFT_SPACE;
  } else if (cfg.auto_punct_commit_key == "off") {
    mcfg.auto_punct_commit_key = OTOHA_AUTO_PUNCT_KEY_OFF;
  } else {
    mcfg.auto_punct_commit_key = OTOHA_AUTO_PUNCT_KEY_CTRL_ENTER;
  }
  return mcfg;
}

void append_matrix_compose_request_fields(nlohmann::json& msg, const OtohaSessionFsm* fsm) {
  if (!fsm) return;
  if (otoha_session_want_matrix(fsm)) {
    msg["want_matrix"] = true;
  }
  const size_t pin_count = otoha_session_matrix_pinned_count(fsm);
  if (pin_count > 0) {
    nlohmann::json spans = nlohmann::json::array();
    for (size_t i = 0; i < pin_count; ++i) {
      OtohaMatrixPinnedSpanView sp{};
      if (!otoha_session_matrix_pinned_at(fsm, i, &sp)) continue;
      spans.push_back({
          {"rel_start", sp.rel_start},
          {"rel_end", sp.rel_end},
          {"text", (sp.text.ptr && sp.text.len > 0) ? std::string(sp.text.ptr, sp.text.len)
                                                    : std::string{}},
          {"explicit_pin", sp.explicit_pin},
      });
    }
    if (!spans.empty()) {
      msg["pinned_spans"] = std::move(spans);
    }
  }
}

bool apply_matrix_payload_json(OtohaSessionFsm* fsm, const nlohmann::json& res) {
  if (!fsm || !res.is_object()) return false;
  auto it = res.find("matrix");
  if (it == res.end() || !it->is_object()) return false;
  const auto& m = *it;

  const size_t word_row_count = get_size_or(m, "word_row_count", 0);
  uint8_t init_zone = OTOHA_MATRIX_ZONE_WORD_ROWS;
  size_t init_col_idx = 0;
  size_t init_row_in_zone = 0;
  if (auto fit = m.find("initial_focus"); fit != m.end() && fit->is_array() && fit->size() >= 3) {
    size_t v = 0;
    if (try_get_size((*fit)[0], v)) {
      init_zone = static_cast<uint8_t>(std::min<size_t>(v, 2u));
    }
    if (try_get_size((*fit)[1], v)) {
      init_col_idx = v;
    }
    if (try_get_size((*fit)[2], v)) {
      init_row_in_zone = v;
    }
  }

  struct OwnedChunk {
    size_t col_start = 0;
    size_t col_end = 0;
    size_t rel_start = 0;
    size_t rel_end = 0;
    std::string current_text;
    float min_margin = 0.0f;
    bool pinned = false;
    bool explicit_pin = false;
    std::vector<std::string> alt_words;
    std::vector<OtohaStrView> alt_views;
  };
  struct OwnedCol {
    size_t col_idx = 0;
    size_t rel_start = 0;
    size_t rel_end = 0;
    std::string current_char;
    float margin = 0.0f;
    bool pinned = false;
    std::vector<std::string> alt_chars;
    std::vector<OtohaStrView> alt_views;
  };

  std::vector<OwnedChunk> chunks_owned;
  std::vector<OtohaMatrixChunkInput> chunks_in;
  if (auto cit = m.find("word_chunks"); cit != m.end() && cit->is_array()) {
    chunks_owned.reserve(cit->size());
    for (const auto& item : *cit) {
      if (!item.is_object()) continue;
      OwnedChunk oc;
      oc.col_start = get_size_or(item, "col_start", 0);
      oc.col_end = get_size_or(item, "col_end", 0);
      oc.rel_start = get_size_or(item, "rel_start", 0);
      oc.rel_end = get_size_or(item, "rel_end", 0);
      oc.current_text = get_string_or(item, "current_text");
      oc.min_margin = get_float_or(item, "min_margin", 0.0f);
      oc.pinned = get_bool_or(item, "pinned", false);
      oc.explicit_pin = get_bool_or(item, "explicit_pin", false);
      if (auto ait = item.find("alt_words"); ait != item.end() && ait->is_array()) {
        oc.alt_words.reserve(ait->size());
        for (const auto& w : *ait) {
          if (w.is_string()) oc.alt_words.push_back(w.get<std::string>());
        }
      }
      chunks_owned.push_back(std::move(oc));
    }
    chunks_in.reserve(chunks_owned.size());
    for (auto& oc : chunks_owned) {
      oc.alt_views.reserve(oc.alt_words.size());
      for (const auto& w : oc.alt_words) {
        oc.alt_views.push_back(OtohaStrView{w.data(), w.size()});
      }
      OtohaMatrixChunkInput ci{};
      ci.col_start = oc.col_start;
      ci.col_end = oc.col_end;
      ci.rel_start = oc.rel_start;
      ci.rel_end = oc.rel_end;
      ci.current_text = oc.current_text.data();
      ci.current_text_len = oc.current_text.size();
      ci.min_margin = oc.min_margin;
      ci.pinned = oc.pinned;
      ci.explicit_pin = oc.explicit_pin;
      ci.alt_words = oc.alt_views.empty() ? nullptr : oc.alt_views.data();
      ci.alt_words_len = oc.alt_views.size();
      chunks_in.push_back(ci);
    }
  }

  std::vector<OwnedCol> cols_owned;
  std::vector<OtohaMatrixColInput> cols_in;
  if (auto lit = m.find("char_columns"); lit != m.end() && lit->is_array()) {
    cols_owned.reserve(lit->size());
    for (const auto& item : *lit) {
      if (!item.is_object()) continue;
      OwnedCol ol;
      ol.col_idx = get_size_or(item, "col_idx", 0);
      ol.rel_start = get_size_or(item, "rel_start", 0);
      ol.rel_end = get_size_or(item, "rel_end", 0);
      ol.current_char = get_string_or(item, "current_char");
      ol.margin = get_float_or(item, "margin", 0.0f);
      ol.pinned = get_bool_or(item, "pinned", false);
      if (auto ait = item.find("alt_chars"); ait != item.end() && ait->is_array()) {
        ol.alt_chars.reserve(ait->size());
        for (const auto& ch : *ait) {
          if (ch.is_string()) ol.alt_chars.push_back(ch.get<std::string>());
        }
      }
      cols_owned.push_back(std::move(ol));
    }
    cols_in.reserve(cols_owned.size());
    for (auto& ol : cols_owned) {
      ol.alt_views.reserve(ol.alt_chars.size());
      for (const auto& ch : ol.alt_chars) {
        ol.alt_views.push_back(OtohaStrView{ch.data(), ch.size()});
      }
      OtohaMatrixColInput ci{};
      ci.col_idx = ol.col_idx;
      ci.rel_start = ol.rel_start;
      ci.rel_end = ol.rel_end;
      ci.current_char = ol.current_char.data();
      ci.current_char_len = ol.current_char.size();
      ci.margin = ol.margin;
      ci.pinned = ol.pinned;
      ci.alt_chars = ol.alt_views.empty() ? nullptr : ol.alt_views.data();
      ci.alt_chars_len = ol.alt_views.size();
      cols_in.push_back(ci);
    }
  }

  const bool ok = otoha_session_matrix_apply_payload(
      fsm, word_row_count, chunks_in.empty() ? nullptr : chunks_in.data(), chunks_in.size(),
      cols_in.empty() ? nullptr : cols_in.data(), cols_in.size(), init_zone, init_col_idx,
      init_row_in_zone);

  for (auto& oc : chunks_owned) {
    zeroize_string(oc.current_text);
    for (auto& w : oc.alt_words) zeroize_string(w);
  }
  for (auto& ol : cols_owned) {
    zeroize_string(ol.current_char);
    for (auto& ch : ol.alt_chars) zeroize_string(ch);
  }
  return ok;
}

bool apply_candidate_punctuated_text_json(OtohaSessionFsm* fsm, size_t idx,
                                          const nlohmann::json& item) {
  // TODO(auto-punct-v1): 解析可选自动标点候选文本并写入会话状态机
  if (!fsm || !item.is_object()) return false;
  auto it = item.find("punctuated_text");
  if (it == item.end() || !it->is_string()) return false;
  std::string punct_text = it->get<std::string>();
  const bool ok =
      otoha_session_set_candidate_punctuated_text(fsm, idx, punct_text.data(), punct_text.size());
  zeroize_string(punct_text);
  return ok;
}

void append_commit_flags_stats_json(nlohmann::json& ev, const OtohaSessionFsm* fsm) {
  if (!fsm) return;
  OtohaFsmCommitFlags flags{};
  if (!otoha_session_last_commit_flags(fsm, &flags)) return;
  ev["chunk_grid_used"] = flags.chunk_grid_used;
  // TODO(auto-punct-v1): 上报自动标点上屏统计标志（零明文布尔位）
  ev["auto_punct_commit"] = flags.auto_punct_commit;
}

}  // namespace otoha

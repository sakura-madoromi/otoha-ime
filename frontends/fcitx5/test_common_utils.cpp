// otoha_common 共享标点映射、预编辑光标定位与 UTF-8/UTF-16 边界单元测试。
//
// 许可证：GPL-3.0-or-later

#include "client_core.h"
#include "ipc_client.h"
#include "otoha_session.h"
#include "preedit_utils.h"

#include <cstdlib>
#include <iostream>
#include <string>

#define OTOHA_CHECK(cond)                                                              \
  do {                                                                                 \
    if (!(cond)) {                                                                     \
      std::cerr << "断言失败 [" << __FILE__ << ":" << __LINE__ << "]: " #cond << "\n"; \
      std::exit(1);                                                                    \
    }                                                                                  \
  } while (0)

int main() {
  // 1. 中文标点映射与成对引号开闭状态翻转
  otoha::QuoteState q;
  OTOHA_CHECK(otoha::map_cn_punctuation(',', &q) == "，");
  OTOHA_CHECK(otoha::map_cn_punctuation('.', &q) == "。");
  OTOHA_CHECK(otoha::map_cn_punctuation('^', &q) == "……");
  OTOHA_CHECK(otoha::map_cn_punctuation('"', &q) == "“");
  OTOHA_CHECK(otoha::map_cn_punctuation('"', &q) == "”");
  OTOHA_CHECK(otoha::map_cn_punctuation('\'', &q) == "‘");
  OTOHA_CHECK(otoha::map_cn_punctuation('\'', &q) == "’");
  OTOHA_CHECK(otoha::map_cn_punctuation('"', &q) == "“");
  q.reset();
  OTOHA_CHECK(otoha::map_cn_punctuation('"', &q) == "“");
  OTOHA_CHECK(otoha::map_cn_punctuation('a', &q).empty());
  OTOHA_CHECK(otoha::map_cn_punctuation('{', &q) == "「");
  OTOHA_CHECK(otoha::map_cn_punctuation('}', &q) == "」");
  OTOHA_CHECK(otoha::map_cn_punctuation_with_brace_mode('{', &q, OTOHA_BRACE_PUNCT_DOUBLE_CORNER) ==
              "『");
  OTOHA_CHECK(otoha::map_cn_punctuation_with_brace_mode('}', &q, OTOHA_BRACE_PUNCT_DOUBLE_CORNER) ==
              "』");
  OTOHA_CHECK(
      otoha::map_cn_punctuation_with_brace_mode('{', &q, OTOHA_BRACE_PUNCT_HALFWIDTH).empty());
  OTOHA_CHECK(otoha::is_calc_char('>') && otoha::is_calc_char(':') && otoha::is_calc_char('a') &&
              otoha::is_calc_char('A') && otoha::is_calc_char(','));
  OTOHA_CHECK(otoha::is_eq_symbol_panel("=fh") && otoha::is_eq_symbol_panel("=SX") &&
              otoha::is_eq_symbol_panel("=help") && !otoha::is_eq_symbol_panel("=100km>mi"));

  // 1.5 协议前缀半角冒号识别
  {
    std::string tail;
    otoha::record_recent_ascii_tail(&tail, "https");
    OTOHA_CHECK(otoha::is_protocol_colon_prefix(tail));
    otoha::record_recent_ascii_tail(&tail, "你好");
    OTOHA_CHECK(!otoha::is_protocol_colon_prefix(tail));
    otoha::record_recent_ascii_tail(&tail, "LocalHost");
    OTOHA_CHECK(otoha::is_protocol_colon_prefix(tail));
    otoha::record_recent_ascii_tail(&tail, "myhttp");
    OTOHA_CHECK(!otoha::is_protocol_colon_prefix(tail));
  }

  // 2. 顶屏标点集合校验
  for (char ch : {',', '.', ';', ':', '!', '?', '\\', '^'}) {
    OTOHA_CHECK(otoha::is_auto_commit_punct_key(ch));
  }
  for (char ch : {'a', '0', '(', '"', '_', '$'}) {
    OTOHA_CHECK(!otoha::is_auto_commit_punct_key(ch));
  }

  // 3. 预编辑展示与光标映射：末尾光标、全拼分节撇号中部光标、双拼非等长展开回退
  {
    const auto [text, cur] = otoha::compute_preedit_display_and_cursor("jintian", "jin'tian", 7);
    OTOHA_CHECK(text == "jin'tian" && cur == 8);
  }
  {
    const auto [text, cur] = otoha::compute_preedit_display_and_cursor("jintian", "jin'tian", 3);
    OTOHA_CHECK(text == "jin'tian" && cur == 3);
  }
  {
    const auto [text, cur] = otoha::compute_preedit_display_and_cursor("jintian", "jin'tian", 4);
    OTOHA_CHECK(text == "jin'tian" && cur == 5);
  }
  {
    // 双拼编码 `jbtm` 展开为 `jin'tian`，光标位于中部时回退原始编码以保证所见即所得编辑
    const auto [text, cur] = otoha::compute_preedit_display_and_cursor("jbtm", "jin'tian", 2);
    OTOHA_CHECK(text == "jbtm" && cur == 2);
  }

  // 4. UTF-8 字符边界回退与 UTF-16 码元换算（含 BMP 汉字与 4 字节 Emoji 代理对）
  {
    const std::string zh = "今天";  // 6 字节，2 个 UTF-16 码元
    OTOHA_CHECK(otoha::clamp_utf8_boundary(zh, 0) == 0);
    OTOHA_CHECK(otoha::clamp_utf8_boundary(zh, 2) == 0);
    OTOHA_CHECK(otoha::clamp_utf8_boundary(zh, 3) == 3);
    OTOHA_CHECK(otoha::clamp_utf8_boundary(zh, 5) == 3);
    OTOHA_CHECK(otoha::clamp_utf8_boundary(zh, 6) == 6);
    OTOHA_CHECK(otoha::utf8_prefix_to_utf16_len(zh, 6) == 2);

    const std::string mixed = "A中😀";  // 1 + 3 + 4 = 8 字节，UTF-16 为 1 + 1 + 2 = 4 码元
    OTOHA_CHECK(otoha::utf8_prefix_to_utf16_len(mixed, mixed.size()) == 4);
    OTOHA_CHECK(otoha::utf8_prefix_to_utf16_len(mixed, 4) == 2);
    // 落在多字节字符中间时向下回退到完整边界，不虚增码元计数
    OTOHA_CHECK(otoha::utf8_prefix_to_utf16_len(mixed, 2) == 1);
    OTOHA_CHECK(otoha::utf8_prefix_to_utf16_len(mixed, 5) == 2);
  }

  // 5. 跨平台应用标识归一化匹配与零化擦除
  {
    OTOHA_CHECK(otoha::app_id_matches("alacritty", "Alacritty.exe"));
    OTOHA_CHECK(otoha::app_id_matches("WindowsTerminal.exe", "windowsterminal"));
    OTOHA_CHECK(otoha::app_id_matches("Terminal", "com.apple.Terminal"));
    OTOHA_CHECK(!otoha::app_id_matches("code", "xcode"));
    otoha::LiveConfig cfg;
    cfg.excluded_apps.insert("KeePassXC");
    cfg.app_mode_overrides["Terminal"] = "en";
    OTOHA_CHECK(cfg.is_app_excluded("keepassxc.exe"));
    OTOHA_CHECK(cfg.is_app_excluded("org.keepassxc.KeePassXC"));
    OTOHA_CHECK(cfg.lookup_app_mode_override("com.apple.Terminal") == "en");

    std::string secret = "yin yu secret payload";
    otoha::zeroize_string(secret);
    OTOHA_CHECK(secret.empty());
  }

  // 6. 跨平台共享前文总结构体 C99 ABI：双段拼接、休眠时钟、双源仲裁与清空擦除
  {
    OtohaContextStore* store = otoha_ctx_store_new();
    OTOHA_CHECK(store != nullptr);
    const std::string app = "org.kde.kate";
    const uint64_t ic = 1001;
    char buf[512];

    const std::string s1 = "在化学实验室做";
    otoha_ctx_store_on_commit(store, app.data(), app.size(), ic, s1.data(), s1.size(), true, true,
                              1000);
    otoha_ctx_store_on_enter(store, app.data(), app.size(), ic, 2000);
    const std::string s2 = "准备开始";
    otoha_ctx_store_on_commit(store, app.data(), app.size(), ic, s2.data(), s2.size(), true, true,
                              3000);

    size_t n = otoha_ctx_store_begin_sentence(store, app.data(), app.size(), ic, false, nullptr, 0,
                                              4000, buf, sizeof(buf));
    OTOHA_CHECK(std::string(buf, n) == "在化学实验室做<TURN>准备开始");

    // 句内复用冻结快照
    char frozen[512];
    size_t fn = otoha_ctx_store_get_frozen(store, app.data(), app.size(), ic, frozen, sizeof(frozen));
    OTOHA_CHECK(std::string(frozen, fn) == "在化学实验室做<TURN>准备开始");

    // 焦点切出保留文本并降级为 Loose，切入可返回预热文本（Loose 态尾随 <TURN> 分隔符）
    otoha_ctx_store_focus_out(store, app.data(), app.size(), ic, 5000);
    size_t wn = otoha_ctx_store_focus_in(store, app.data(), app.size(), ic, 6000, buf, sizeof(buf));
    OTOHA_CHECK(std::string(buf, wn) == "在化学实验室做<TURN>准备开始<TURN>");

    // 裸退格弹出末尾单字，清空总开关擦除全部槽位
    otoha_ctx_store_on_bare_backspace(store, app.data(), app.size(), ic, 7000);
    n = otoha_ctx_store_begin_sentence(store, app.data(), app.size(), ic, false, nullptr, 0, 8000,
                                       buf, sizeof(buf));
    OTOHA_CHECK(std::string(buf, n) == "在化学实验室做<TURN>准备开<TURN>");

    otoha_ctx_store_clear_all(store);
    n = otoha_ctx_store_begin_sentence(store, app.data(), app.size(), ic, false, nullptr, 0, 9000,
                                       buf, sizeof(buf));
    OTOHA_CHECK(n == 0);
    otoha_ctx_store_free(store);
  }

  // 7. 二维多粒度修订矩阵配置同步、IPC 请求/响应编解码与自动标点预留热键
  {
    otoha::LiveConfig cfg;
    uint64_t ver = 0;
    const nlohmann::json jcfg = {
        {"chunk_grid_enabled", true},
        {"chunk_grid_trigger_key", "tab"},
        {"chunk_repredict_mode", "explicit"},
        {"chunk_low_margin_threshold", 9.0},
        {"auto_punct_enabled", false},
        {"auto_punct_commit_key", "ctrl_enter"},
        {"auto_punct_ghost_preview", true},
        {"model_supports_auto_punct", false},
        {"adaptive_candidate_count", false},
        {"tab_beam_width", 25},
    };
    otoha::apply_config_json(cfg, &ver, jcfg, 7);
    OTOHA_CHECK(ver == 7);
    OTOHA_CHECK(!cfg.adaptive_candidate_count);
    OTOHA_CHECK(cfg.tab_beam_width == 16);
    OTOHA_CHECK(cfg.chunk_grid_enabled);
    OTOHA_CHECK(cfg.chunk_grid_trigger_key == "tab");
    OTOHA_CHECK(cfg.chunk_repredict_mode == "explicit");
    OTOHA_CHECK(cfg.chunk_low_margin_threshold == 5.0f);
    OTOHA_CHECK(!cfg.auto_punct_enabled);
    OTOHA_CHECK(cfg.auto_punct_commit_key == "ctrl_enter");
    OTOHA_CHECK(!cfg.model_supports_auto_punct);

    const OtohaMatrixConfig mcfg = otoha::to_matrix_config(cfg);
    OTOHA_CHECK(mcfg.chunk_grid_enabled);
    OTOHA_CHECK(mcfg.chunk_grid_trigger_key == OTOHA_MATRIX_TRIGGER_TAB);
    OTOHA_CHECK(mcfg.chunk_repredict_mode == OTOHA_MATRIX_REPREDICT_EXPLICIT);
    OTOHA_CHECK(!mcfg.auto_punct_enabled);
    OTOHA_CHECK(mcfg.auto_punct_commit_key == OTOHA_AUTO_PUNCT_KEY_CTRL_ENTER);

    // 切回默认 ctrl_down + lock_left_auto 验证 FSM 展开、Ctrl+Enter 放行与载荷灌入
    cfg.chunk_grid_trigger_key = "ctrl_down";
    cfg.chunk_repredict_mode = "lock_left_auto";
    OtohaSessionFsm* fsm = otoha_fsm_new();
    OTOHA_CHECK(fsm != nullptr);
    const OtohaMatrixConfig mcfg2 = otoha::to_matrix_config(cfg);
    otoha_session_set_matrix_config(fsm, &mcfg2);
    OtohaFsmConfig fcfg{};
    fcfg.page_size = 7;
    fcfg.horizontal_nav = true;
    fcfg.cycle_key = OTOHA_FSM_CYCLE_TAB;
    fcfg.hint_delay_ms = 400;

    for (char ch : std::string("nihao")) {
      OtohaFsmKeyEvent ev{};
      ev.key = OTOHA_FSM_KEY_ASCII;
      ev.ascii_ch = static_cast<uint8_t>(ch);
      (void)otoha_fsm_on_key(fsm, ev, &fcfg);
    }

    // auto_punct_enabled == false 时 Ctrl+Enter 不被吞掉
    OtohaFsmKeyEvent ctrl_enter{};
    ctrl_enter.key = OTOHA_FSM_KEY_RETURN;
    ctrl_enter.mods = OTOHA_FSM_MOD_CTRL;
    const OtohaFsmOutcome ce_out = otoha_fsm_on_key(fsm, ctrl_enter, &fcfg);
    OTOHA_CHECK(!ce_out.consumed);

    // 尚无候选时 Ctrl+Down 不展开空矩阵（与 otoha-session #338-7 防护一致）
    OtohaFsmKeyEvent ctrl_down{};
    ctrl_down.key = OTOHA_FSM_KEY_DOWN;
    ctrl_down.mods = OTOHA_FSM_MOD_CTRL;
    const OtohaFsmOutcome empty_cd = otoha_fsm_on_key(fsm, ctrl_down, &fcfg);
    OTOHA_CHECK(!empty_cd.need_compose && !otoha_session_want_matrix(fsm));

    // 灌入首选候选后，按 Ctrl+Down 请求展开二维矩阵
    const char* t = "你好";
    OtohaFsmCandidateInput ci{};
    ci.text = t;
    ci.text_len = std::strlen(t);
    (void)otoha_fsm_apply_compose_response(fsm, false, nullptr, 0, false, 0, &ci, 1, 1, false,
                                           400, false, &fcfg);
    const OtohaFsmOutcome cd_out = otoha_fsm_on_key(fsm, ctrl_down, &fcfg);
    OTOHA_CHECK(cd_out.consumed && cd_out.need_compose);
    OTOHA_CHECK(otoha_session_want_matrix(fsm));

    nlohmann::json req = {{"type", "compose"}};
    otoha::append_matrix_compose_request_fields(req, fsm);
    OTOHA_CHECK(req.value("want_matrix", false));

    const nlohmann::json res = {
        {"matrix",
         {
             {"word_row_count", 1},
             {"initial_focus", nlohmann::json::array({1, 0, 0})},
             {"word_chunks",
              nlohmann::json::array({{{"col_start", 0},
                                      {"col_end", 2},
                                      {"rel_start", 0},
                                      {"rel_end", 5},
                                      {"current_text", "你好"},
                                      {"min_margin", 0.2},
                                      {"pinned", false},
                                      {"explicit_pin", false},
                                      {"alt_words", nlohmann::json::array({"拟好"})}}})},
             {"char_columns",
              nlohmann::json::array({{{"col_idx", 0},
                                      {"rel_start", 0},
                                      {"rel_end", 2},
                                      {"current_char", "你"},
                                      {"margin", 0.2},
                                      {"pinned", false},
                                      {"alt_chars", nlohmann::json::array({"拟", "尼", "泥", "逆", "妮"})}},
                                     {{"col_idx", 1},
                                      {"rel_start", 2},
                                      {"rel_end", 5},
                                      {"current_char", "好"},
                                      {"margin", 1.2},
                                      {"pinned", false},
                                      {"alt_chars", nlohmann::json::array({"号", "耗"})}}})},
         }},
    };
    OTOHA_CHECK(otoha::apply_matrix_payload_json(fsm, res));
    OTOHA_CHECK(otoha_session_is_matrix_active(fsm));

    OtohaMatrixInfo mi{};
    OTOHA_CHECK(otoha_session_matrix_info(fsm, &mi));
    OTOHA_CHECK(mi.active && mi.chunk_count == 1 && mi.col_count == 2 && mi.zone == 1);

    // 独立滚动第 0 列不应影响第 1 列
    OTOHA_CHECK(otoha_session_matrix_scroll_col(fsm, 0, 1));
    OtohaMatrixColView c0{}, c1{};
    OTOHA_CHECK(otoha_session_matrix_col_at(fsm, 0, &c0) && c0.scroll_offset == 1);
    OTOHA_CHECK(otoha_session_matrix_col_at(fsm, 1, &c1) && c1.scroll_offset == 0);

    // 验证统计标志写入
    nlohmann::json ev = {{"chars", 2}};
    otoha::append_commit_flags_stats_json(ev, fsm);
    OTOHA_CHECK(ev.contains("chunk_grid_used") && ev.contains("auto_punct_commit"));

    // 验证 punctuated_text 写入（TODO(auto-punct-v1)）
    (void)otoha_fsm_apply_compose_response(fsm, false, nullptr, 0, false, 0, &ci, 1, 1, false,
                                           400, false, &fcfg);
    OTOHA_CHECK(otoha::apply_candidate_punctuated_text_json(
        fsm, 0, nlohmann::json{{"punctuated_text", "你好。"}}));

    // 验证 auto_punct_enabled 受 model_supports_auto_punct 门控
    cfg.auto_punct_enabled = true;
    cfg.model_supports_auto_punct = false;
    OTOHA_CHECK(!otoha::to_matrix_config(cfg).auto_punct_enabled);
    cfg.model_supports_auto_punct = true;
    OTOHA_CHECK(otoha::to_matrix_config(cfg).auto_punct_enabled);

    // 验证 apply_matrix_payload_json 对 null / 错误类型字段不抛异常
    const nlohmann::json bad_res = {
        {"matrix",
         {
             {"word_row_count", nullptr},
             {"word_chunks",
              nlohmann::json::array({{{"col_start", nullptr},
                                      {"col_end", "bad"},
                                      {"rel_start", nullptr},
                                      {"rel_end", false},
                                      {"current_text", nullptr},
                                      {"min_margin", nullptr},
                                      {"pinned", "nope"},
                                      {"alt_words", nlohmann::json::array({nullptr, 42})}}})},
             {"char_columns",
              nlohmann::json::array({{{"col_idx", nullptr},
                                      {"rel_start", "bad"},
                                      {"rel_end", nullptr},
                                      {"current_char", 123},
                                      {"margin", "nan"},
                                      {"pinned", nullptr},
                                      {"alt_chars", nlohmann::json::array({nullptr, true})}}})},
         }},
    };
    (void)otoha::apply_matrix_payload_json(fsm, bad_res);

    // 验证 otoha_session_matrix_collapse 收起活跃矩阵且保留 raw
    OTOHA_CHECK(otoha::apply_matrix_payload_json(fsm, res));
    OTOHA_CHECK(otoha_session_is_matrix_active(fsm));
    otoha_session_matrix_collapse(fsm);
    OTOHA_CHECK(!otoha_session_is_matrix_active(fsm));
    const OtohaStrView raw_after = otoha_fsm_raw_view(fsm);
    OTOHA_CHECK(raw_after.ptr != nullptr && std::string(raw_after.ptr, raw_after.len) == "nihao");

    otoha_fsm_free(fsm);

    // 验证空输入态 Ctrl+Enter 在 auto_punct_enabled == false 时仍归档 submitted_history 且不吞键
    OtohaSessionFsm* empty_fsm = otoha_fsm_new();
    OTOHA_CHECK(empty_fsm != nullptr);
    cfg.auto_punct_enabled = false;
    cfg.model_supports_auto_punct = false;
    const OtohaMatrixConfig empty_mcfg = otoha::to_matrix_config(cfg);
    otoha_session_set_matrix_config(empty_fsm, &empty_mcfg);
    const OtohaFsmOutcome empty_ce = otoha_fsm_on_key(empty_fsm, ctrl_enter, &fcfg);
    OTOHA_CHECK(!empty_ce.consumed);
    OTOHA_CHECK(empty_ce.direct_ctx_action == OTOHA_FSM_DIRECT_CTX_ENTER);
    otoha_fsm_free(empty_fsm);
  }

  std::cout << "test_common_utils passed\n";
  return 0;
}

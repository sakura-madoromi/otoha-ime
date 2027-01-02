// C++20 <-> Rust otoha-ui-renderer C99 ABI 静态链接冒烟测试。
// 许可证：GPL-3.0-or-later
#include "otoha_ui_renderer.h"

#include <cassert>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

int main() {
  OtohaUiRenderer* ui = otoha_ui_new();
  assert(ui != nullptr);

  OtohaUiConfig cfg{};
  cfg.theme = OTOHA_UI_THEME_DARK;
  cfg.reduced_motion = 0;
  cfg.font_size_px = 17.5f;
  cfg.scale_factor = 1.5f;
  cfg.max_logical_w = 920;
  otoha_ui_set_config(ui, &cfg);

  const std::string preedit = "ni'hao'shi'jie";
  const std::string l1 = "1", t1 = "你好世界", c1 = "";
  const std::string l2 = "2", t2 = "你好", c2 = "";

  OtohaUiCandidateInput cands[2]{};
  cands[0] = {l1.data(), l1.size(), t1.data(), t1.size(), c1.data(), c1.size(), 0, t1.size()};
  cands[1] = {l2.data(), l2.size(), t2.data(), t2.size(), c2.data(), c2.size(), 0, t2.size()};

  OtohaUiSnapshotInput snap{};
  snap.preedit_ptr = preedit.data();
  snap.preedit_len = preedit.size();
  snap.preedit_cursor = static_cast<int32_t>(preedit.size());
  snap.candidates = cands;
  snap.candidate_count = 2;
  snap.cursor_index = 0;
  snap.page_index = 0;
  snap.has_prev_page = 0;
  snap.has_next_page = 1;
  snap.visible = 1;

  otoha_ui_update_snapshot(ui, &snap, 100);
  OtohaUiFrameMetrics m = otoha_ui_measure(ui, 100);
  assert(m.visible == 1);
  assert(m.logical_w > 60 && m.logical_h > 30);
  assert(m.buffer_w >= m.logical_w && m.buffer_h >= m.logical_h);
  assert(m.needs_next_frame == 1);

  std::vector<uint8_t> buf(static_cast<size_t>(m.buffer_w) * m.buffer_h * 4, 0);
  bool more = otoha_ui_render_bgra(ui, 100, buf.data(), m.buffer_w, m.buffer_h, m.buffer_w * 4);
  assert(more);

  // 推进至收敛帧并验证非零像素与零后续帧
  bool more_settled =
      otoha_ui_render_bgra(ui, 400, buf.data(), m.buffer_w, m.buffer_h, m.buffer_w * 4);
  assert(!more_settled);

  size_t non_zero = 0;
  for (uint8_t b : buf) {
    if (b != 0) ++non_zero;
  }
  assert(non_zero > 200);

  // 验证微樱深/浅主题枚举可通过 C99 ABI 正常切换并渲染非零像素
  for (uint8_t theme_id : {static_cast<uint8_t>(OTOHA_UI_THEME_SAKURA_DARK),
                           static_cast<uint8_t>(OTOHA_UI_THEME_SAKURA_LIGHT)}) {
    cfg.theme = theme_id;
    otoha_ui_set_config(ui, &cfg);
    otoha_ui_update_snapshot(ui, &snap, 420 + theme_id * 10);
    OtohaUiFrameMetrics ms = otoha_ui_measure(ui, 420 + theme_id * 10);
    assert(ms.visible == 1);
    std::vector<uint8_t> sbuf(static_cast<size_t>(ms.buffer_w) * ms.buffer_h * 4, 0);
    otoha_ui_render_bgra(
        ui, 420 + theme_id * 10, sbuf.data(), ms.buffer_w, ms.buffer_h, ms.buffer_w * 4);
    size_t s_non_zero = 0;
    for (uint8_t b : sbuf) {
      if (b != 0) ++s_non_zero;
    }
    assert(s_non_zero > 200);
  }
  cfg.theme = OTOHA_UI_THEME_DARK;
  otoha_ui_set_config(ui, &cfg);

  // 验证悬停目标去重与带时间戳 85ms 交叉淡入淡出
  assert(otoha_ui_set_hover_at(ui, 1, 460));
  assert(!otoha_ui_set_hover_at(ui, 1, 465));
  assert(otoha_ui_measure(ui, 490).needs_next_frame == 1);
  assert(otoha_ui_set_hover_at(ui, -1, 490));
  assert(!otoha_ui_set_hover_at(ui, -1, 495));

  // 验证 Commit 语义 65ms 退场与自动复位，随后测试普通 Cancel 75ms 退场与 reset_immediate
  otoha_ui_set_next_exit_reason(ui, OTOHA_UI_EXIT_COMMIT);
  snap.visible = 0;
  otoha_ui_update_snapshot(ui, &snap, 500);
  assert(otoha_ui_measure(ui, 530).visible == 1);
  OtohaUiFrameMetrics m_hidden = otoha_ui_measure(ui, 575);
  assert(m_hidden.visible == 0);
  assert(m_hidden.needs_next_frame == 0);

  snap.visible = 1;
  otoha_ui_update_snapshot(ui, &snap, 600);
  snap.visible = 0;
  otoha_ui_update_snapshot(ui, &snap, 620);
  assert(otoha_ui_measure(ui, 650).visible == 1);
  assert(otoha_ui_measure(ui, 705).visible == 0);

  snap.visible = 1;
  otoha_ui_update_snapshot(ui, &snap, 710);
  otoha_ui_reset_immediate(ui);
  assert(otoha_ui_measure(ui, 710).visible == 0);

  // 验证二维多粒度词组修订矩阵 C99 ABI：渲染、命中测试、悬停去重与切回单行态
  const std::string m_pre = "wo'qu'kai'hui";
  const std::string w0 = "我去", w0a = "握拳";
  const std::string w1 = "开会", w1a = "开回";
  const OtohaUiUtf8Slice w0_alts[1] = {{w0a.data(), w0a.size()}};
  const OtohaUiUtf8Slice w1_alts[1] = {{w1a.data(), w1a.size()}};
  OtohaUiMatrixChunk mchunks[2]{};
  mchunks[0] = {0, 2, w0.data(), w0.size(), 0.2f, 1, 1, w0_alts, 1};
  mchunks[1] = {2, 4, w1.data(), w1.size(), 0.1f, 0, 0, w1_alts, 1};

  const std::string chs[4] = {"我", "去", "开", "会"};
  const std::string a0[5] = {"握", "卧", "沃", "挝", "窝"};
  const std::string a1[2] = {"取", "区"};
  const OtohaUiUtf8Slice ca0[5] = {{a0[0].data(), a0[0].size()},
                                   {a0[1].data(), a0[1].size()},
                                   {a0[2].data(), a0[2].size()},
                                   {a0[3].data(), a0[3].size()},
                                   {a0[4].data(), a0[4].size()}};
  const OtohaUiUtf8Slice ca1[2] = {{a1[0].data(), a1[0].size()}, {a1[1].data(), a1[1].size()}};
  OtohaUiMatrixCharCol mcols[4]{};
  mcols[0] = {0, chs[0].data(), chs[0].size(), 0.2f, 1, 0, ca0, 5};
  mcols[1] = {1, chs[1].data(), chs[1].size(), 0.8f, 1, 0, ca1, 2};
  mcols[2] = {2, chs[2].data(), chs[2].size(), 0.1f, 0, 0, ca1, 2};
  mcols[3] = {3, chs[3].data(), chs[3].size(), 0.9f, 0, 0, ca1, 2};

  const std::string ghost = "。";
  OtohaUiMatrixState mstate{};
  mstate.preedit_ptr = m_pre.data();
  mstate.preedit_len = m_pre.size();
  mstate.preedit_cursor = static_cast<int32_t>(m_pre.size());
  mstate.ghost_punct_ptr = ghost.data();
  mstate.ghost_punct_len = ghost.size();
  mstate.chunks = mchunks;
  mstate.chunk_count = 2;
  mstate.char_cols = mcols;
  mstate.char_col_count = 4;
  mstate.word_row_count = 1;
  mstate.visible_char_rows = 4;
  mstate.focus_zone = OTOHA_UI_MATRIX_ZONE_WORD_ROWS;
  mstate.focus_col_idx = 2;
  mstate.focus_row_in_zone = 0;
  mstate.low_margin_threshold = 0.35f;
  mstate.visible = 1;

  otoha_ui_update_matrix(ui, &mstate, 800);
  OtohaUiFrameMetrics mm = otoha_ui_measure_matrix(ui, 800);
  assert(mm.visible == 1 && mm.buffer_w > 100 && mm.buffer_h > 100);
  std::vector<uint8_t> mbuf(static_cast<size_t>(mm.buffer_w) * mm.buffer_h * 4, 0);
  (void)otoha_ui_render_matrix_bgra(ui, 1100, mbuf.data(), mm.buffer_w, mm.buffer_h,
                                    mm.buffer_w * 4);
  size_t m_non_zero = 0;
  for (uint8_t b : mbuf) {
    if (b != 0) ++m_non_zero;
  }
  assert(m_non_zero > 500);

  OtohaUiMatrixHit mhit = otoha_ui_matrix_hit_test(ui, 2.0f, 2.0f);
  assert(mhit.kind == OTOHA_UI_MATRIX_HIT_NONE);
  assert(!otoha_ui_matrix_set_hover(ui, &mhit));

  // TODO(auto-punct-v1): 单行态幽灵标点覆盖接口与矩阵切回单行态
  otoha_ui_set_ghost_punct(ui, ghost.data(), ghost.size());
  snap.visible = 1;
  otoha_ui_update_snapshot(ui, &snap, 1200);
  OtohaUiFrameMetrics back = otoha_ui_measure(ui, 1200);
  assert(back.visible == 1);
  otoha_ui_set_ghost_punct(ui, nullptr, 0);

  // 验证性能感知三档动效接口（otoha_ui_set_motion_tier）：
  // 1) LITE 档首次呼出需有入场补间并在 95ms 内收敛，退场立即隐藏（零退场残帧）
  otoha_ui_reset_immediate(ui);
  otoha_ui_set_motion_tier(ui, OTOHA_UI_MOTION_TIER_LITE);
  snap.visible = 1;
  otoha_ui_update_snapshot(ui, &snap, 2000);
  OtohaUiFrameMetrics ml_enter = otoha_ui_measure(ui, 2000);
  assert(ml_enter.visible == 1);
  assert(ml_enter.needs_next_frame == 1);
  std::vector<uint8_t> lbuf(static_cast<size_t>(ml_enter.buffer_w) * ml_enter.buffer_h * 4, 0);
  assert(otoha_ui_render_bgra(ui, 2000, lbuf.data(), ml_enter.buffer_w, ml_enter.buffer_h,
                              ml_enter.buffer_w * 4));
  OtohaUiFrameMetrics ml_settled = otoha_ui_measure(ui, 2095);
  assert(ml_settled.visible == 1);
  assert(ml_settled.needs_next_frame == 0);
  lbuf.assign(static_cast<size_t>(ml_settled.buffer_w) * ml_settled.buffer_h * 4, 0);
  assert(!otoha_ui_render_bgra(ui, 2095, lbuf.data(), ml_settled.buffer_w, ml_settled.buffer_h,
                               ml_settled.buffer_w * 4));

  snap.visible = 0;
  otoha_ui_update_snapshot(ui, &snap, 2110);
  OtohaUiFrameMetrics ml_exit = otoha_ui_measure(ui, 2110);
  assert(ml_exit.visible == 0);
  assert(ml_exit.needs_next_frame == 0);

  // 2) REDUCED 档首次呼出与渲染均为零后续帧，退场同样立即隐藏
  otoha_ui_set_motion_tier(ui, OTOHA_UI_MOTION_TIER_REDUCED);
  snap.visible = 1;
  otoha_ui_update_snapshot(ui, &snap, 2200);
  OtohaUiFrameMetrics mr_enter = otoha_ui_measure(ui, 2200);
  assert(mr_enter.visible == 1);
  assert(mr_enter.needs_next_frame == 0);
  std::vector<uint8_t> rbuf(static_cast<size_t>(mr_enter.buffer_w) * mr_enter.buffer_h * 4, 0);
  assert(!otoha_ui_render_bgra(ui, 2200, rbuf.data(), mr_enter.buffer_w, mr_enter.buffer_h,
                               mr_enter.buffer_w * 4));
  size_t r_non_zero = 0;
  for (uint8_t b : rbuf) {
    if (b != 0) ++r_non_zero;
  }
  assert(r_non_zero > 200);

  snap.visible = 0;
  otoha_ui_update_snapshot(ui, &snap, 2220);
  OtohaUiFrameMetrics mr_exit = otoha_ui_measure(ui, 2220);
  assert(mr_exit.visible == 0);
  assert(mr_exit.needs_next_frame == 0);
  otoha_ui_set_motion_tier(ui, OTOHA_UI_MOTION_TIER_FULL);

  otoha_ui_free(ui);
  std::cout << "test_otoha_ui_ffi passed (buf=" << m.buffer_w << "x" << m.buffer_h
            << ", non_zero_bytes=" << non_zero << ", matrix_non_zero=" << m_non_zero << ")\n";
  return 0;
}

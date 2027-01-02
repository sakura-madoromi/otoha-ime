// Fcitx5 候选面板渲染、只读提示条、神经下划线词条与停手提示定时器。
//
// 许可证：GPL-3.0-or-later
#include "otoha_engine.h"

#include <fcitx-utils/capabilityflags.h>
#if __has_include(<fcitx-utils/eventloopinterface.h>)
#include <fcitx-utils/eventloopinterface.h>
#else
#include <fcitx-utils/event.h>
#endif
#include <fcitx-utils/textformatflags.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputpanel.h>
#include <fcitx/text.h>
#include <fcitx/userinterfacemanager.h>

#include <dlfcn.h>

#include <algorithm>
#include <ctime>
#include <type_traits>

namespace otoha::fcitx5_addon {
namespace {

/// 运行时动态探测 libFcitx5Core 是否导出 CandidateWord::setComment（Fcitx5 5.1.8+）。
[[maybe_unused]] bool trySetCandidateCommentRuntime(fcitx::CandidateWord* word,
                                                    const std::string& comment) {
  if (!word || comment.empty()) return false;
  using SetCommentFn = void (*)(fcitx::CandidateWord*, fcitx::Text);
  static const SetCommentFn fn = []() -> SetCommentFn {
    void* sym = ::dlsym(RTLD_DEFAULT, "_ZN5fcitx13CandidateWord10setCommentENS_4TextE");
    return reinterpret_cast<SetCommentFn>(sym);
  }();
  if (!fn) return false;
  fn(word, fcitx::Text(comment));
  return true;
}

/// 按神经预测下划线字节数构造带分段下划线格式的 Fcitx5 Text。
fcitx::Text buildCandidateText(const std::string& text, size_t ul_bytes) {
  fcitx::Text out;
  const size_t clamped = otoha::clamp_utf8_boundary(text, ul_bytes);
  if (clamped == 0) {
    out.append(text, fcitx::TextFormatFlag::NoFlag);
  } else if (clamped >= text.size()) {
    out.append(text, fcitx::TextFormatFlag::Underline);
  } else {
    out.append(text.substr(0, clamped), fcitx::TextFormatFlag::Underline);
    out.append(text.substr(clamped), fcitx::TextFormatFlag::NoFlag);
  }
  return out;
}

/// 支持神经下划线与鼠标点选的原生候选词条。
class OtohaCandidateWord final : public fcitx::CandidateWord {
 public:
  OtohaCandidateWord(OtohaEngine* engine, size_t index, const std::string& text,
                     const std::string& comment, size_t underline_bytes, bool show_underline)
      : fcitx::CandidateWord(buildCandidateText(text, show_underline ? underline_bytes : 0)),
        engine_(engine),
        index_(index) {
    attachComment(comment);
  }

  void select(fcitx::InputContext* ic) const override {
    if (engine_ && ic) {
      engine_->selectCandidateByIndex(ic, index_);
    }
  }

 private:
  template <typename Base = fcitx::CandidateWord>
  void attachComment(const std::string& comment) {
    if (comment.empty()) return;
    if constexpr (std::is_constructible_v<fcitx::DisplayOnlyCandidateWord, fcitx::Text,
                                          fcitx::Text>) {
      this->Base::setComment(fcitx::Text(comment));
    } else if (!trySetCandidateCommentRuntime(this, comment)) {
      fcitx::Text merged = this->text();
      merged.append(" " + comment, fcitx::TextFormatFlag::NoFlag);
      this->setText(std::move(merged));
    }
  }

  OtohaEngine* engine_;
  size_t index_;
};

/// ClassicUI / KIMPanel 优雅降级态下的二维矩阵备选词条（点击直接调用矩阵确认）。
class OtohaMatrixFallbackWord final : public fcitx::CandidateWord {
 public:
  OtohaMatrixFallbackWord(OtohaEngine* engine, uint8_t zone, size_t col_idx, size_t row_in_zone,
                          const std::string& text, const std::string& comment)
      : fcitx::CandidateWord(fcitx::Text(text)),
        engine_(engine),
        zone_(zone),
        col_idx_(col_idx),
        row_in_zone_(row_in_zone) {
    attachComment(comment);
  }

  void select(fcitx::InputContext* ic) const override {
    if (engine_ && ic) {
      (void)engine_->bridgeMatrixClickCell(ic, zone_, col_idx_, row_in_zone_, false);
    }
  }

 private:
  template <typename Base = fcitx::CandidateWord>
  void attachComment(const std::string& comment) {
    if (comment.empty()) return;
    if constexpr (std::is_constructible_v<fcitx::DisplayOnlyCandidateWord, fcitx::Text,
                                          fcitx::Text>) {
      this->Base::setComment(fcitx::Text(comment));
    } else if (!trySetCandidateCommentRuntime(this, comment)) {
      fcitx::Text merged = this->text();
      merged.append(" " + comment, fcitx::TextFormatFlag::NoFlag);
      this->setText(std::move(merged));
    }
  }

  OtohaEngine* engine_;
  uint8_t zone_;
  size_t col_idx_;
  size_t row_in_zone_;
};

}  // namespace

void OtohaEngine::showNotice(fcitx::InputContext* ic, OtohaState* st, const std::string& label,
                             const std::string& comment) {
  if (!st || !st->fsm_) return;
  st->cancelHintTimer();
  otoha_fsm_apply_readonly_notice(st->fsm_, label.data(), label.size(), comment.data(),
                                  comment.size());
  renderPanel(ic, st);
}

void OtohaEngine::scheduleHintTimer(fcitx::InputContext* ic, OtohaState* st) {
  if (!st || !st->fsm_) return;
  st->cancelHintTimer();
  OtohaFsmStateSummary sum{};
  if (!otoha_fsm_state_summary(st->fsm_, &sum)) return;
  if (!sum.hint_eligible || sum.hint_revealed || sum.hint_delay_ms <= 0 || sum.cycle_index != 0 ||
      !sum.is_composing) {
    return;
  }
  const uint64_t target_gen = st->hint_generation_;
  const uint64_t delay_us =
      static_cast<uint64_t>(std::clamp(sum.hint_delay_ms, 1, 2000)) * 1000ULL;
  auto ic_ref = ic->watch();
  st->hint_timer_ = instance_->eventLoop().addTimeEvent(
      CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + delay_us, 10000,
      [this, ic_ref, target_gen](fcitx::EventSourceTime*, uint64_t) {
        auto* target_ic = ic_ref.get();
        if (!target_ic || instance_->inputMethod(target_ic) != "otoha") return true;
        auto* target_st = target_ic->propertyFor(&factory_);
        if (!target_st || !target_st->fsm_ || target_st->hint_generation_ != target_gen) {
          return true;
        }
        if (otoha_fsm_on_hint_timer_fired(target_st->fsm_)) {
          composeAndRender(target_ic, target_st, true);
        }
        return true;
      });
}

void OtohaEngine::renderPanel(fcitx::InputContext* ic, OtohaState* st) {
  auto& panel = ic->inputPanel();
  panel.reset();
  if (!st || !st->fsm_) {
    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    return;
  }

  OtohaFsmStateSummary sum{};
  if (!otoha_fsm_state_summary(st->fsm_, &sum) || !sum.is_composing) {
    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    return;
  }

  const std::string raw = viewToString(otoha_fsm_raw_view(st->fsm_));
  const std::string confirmed = viewToString(otoha_fsm_confirmed_view(st->fsm_));
  const std::string display_preedit = viewToString(otoha_fsm_display_preedit_view(st->fsm_));

  const size_t seg_start = std::min(sum.seg_start, raw.size());
  const std::string tail = raw.substr(seg_start);
  const size_t clamped_cursor = std::clamp(sum.cursor, seg_start, raw.size());
  const auto [vis_tail, tail_cursor] = otoha::compute_preedit_display_and_cursor(
      tail, display_preedit, clamped_cursor - seg_start);
  fcitx::Text preedit;
  if (!confirmed.empty()) {
    preedit.append(confirmed, fcitx::TextFormatFlag::NoFlag);
  }
  preedit.append(vis_tail, fcitx::TextFormatFlag::NoFlag);
  preedit.setCursor(static_cast<int>(confirmed.size() + tail_cursor));
  // 统一在候选窗顶部显示预编辑串，不再支持将预编辑注入原输入框（clientPreedit）
  panel.setPreedit(preedit);

  // 二维多粒度词组修订矩阵激活态：
  // - 当 `otohaui` 可用时，原生 UI 插件通过同进程 dlsym 桥接直接零拷贝渲染二维网格；
  // - 当 `otohaui` 禁用或不可用（ClassicUI / KIMPanel）时，优雅降级为 auxUp 整句条 + 竖排备选列表。
  if (!sum.readonly_notice && otoha_session_is_matrix_active(st->fsm_)) {
    OtohaMatrixInfo mi{};
    if (otoha_session_matrix_info(st->fsm_, &mi) && mi.active && mi.col_count > 0) {
      if (instance_->userInterfaceManager().currentUI() != "otohaui") {
        fcitx::Text aux_up;
        size_t active_chunk_idx = mi.chunk_count;
        for (size_t i = 0; i < mi.chunk_count; ++i) {
          OtohaMatrixChunkView ch{};
          if (!otoha_session_matrix_chunk_at(st->fsm_, i, &ch)) continue;
          if (i > 0) {
            aux_up.append(" ", fcitx::TextFormatFlag::NoFlag);
          }
          const bool is_active = (mi.col_idx >= ch.col_start && mi.col_idx < ch.col_end);
          if (is_active) active_chunk_idx = i;
          std::string label = viewToString(ch.current_text);
          if (ch.pinned) {
            label += "🔒";
          } else if (ch.min_margin < cfg_.chunk_low_margin_threshold) {
            label += "﹏";
          }
          if (is_active) {
            aux_up.append("[" + label + "]", fcitx::TextFormatFlag::HighLight);
          } else {
            aux_up.append(label, fcitx::TextFormatFlag::NoFlag);
          }
        }
        panel.setAuxUp(aux_up);

        auto clist = std::make_unique<fcitx::CommonCandidateList>();
        clist->setLayoutHint(fcitx::CandidateLayoutHint::Vertical);
        clist->setCursorPositionAfterPaging(fcitx::CursorPositionAfterPaging::ResetToFirst);

        int focused_idx = -1;
        // 1) 当前词块的多字替换备选词
        if (active_chunk_idx < mi.chunk_count) {
          OtohaMatrixChunkView ch{};
          if (otoha_session_matrix_chunk_at(st->fsm_, active_chunk_idx, &ch)) {
            for (size_t r = 0; r < ch.alt_words_len; ++r) {
              const std::string alt =
                  viewToString(otoha_session_matrix_chunk_alt_at(st->fsm_, active_chunk_idx, r));
              if (alt.empty()) continue;
              if (mi.zone == OTOHA_MATRIX_ZONE_WORD_ROWS && mi.row_in_zone == r) {
                focused_idx = clist->totalSize();
              }
              clist->append<OtohaMatrixFallbackWord>(this, OTOHA_MATRIX_ZONE_WORD_ROWS,
                                                     ch.col_start, r, alt, "词");
            }
          }
        }
        // 2) 当前音节列可视 4 行单字替换备选
        OtohaMatrixColView col{};
        if (otoha_session_matrix_col_at(st->fsm_, mi.col_idx, &col)) {
          const size_t vis_count =
              (col.alt_chars_len > col.scroll_offset)
                  ? std::min<size_t>(OTOHA_MATRIX_VISIBLE_CHAR_ROWS,
                                     col.alt_chars_len - col.scroll_offset)
                  : 0;
          const bool more_above = (col.scroll_offset > 0);
          const bool more_below =
              (col.scroll_offset + OTOHA_MATRIX_VISIBLE_CHAR_ROWS < col.alt_chars_len);
          for (size_t vr = 0; vr < vis_count; ++vr) {
            const size_t abs_idx = col.scroll_offset + vr;
            const std::string alt =
                viewToString(otoha_session_matrix_col_alt_at(st->fsm_, mi.col_idx, abs_idx));
            if (alt.empty()) continue;
            std::string comment = "字";
            if (vr == 0 && more_above) comment += "▴";
            if (vr + 1 == vis_count && more_below) comment += "▾";
            if (mi.zone == OTOHA_MATRIX_ZONE_CHAR_ROWS && mi.row_in_zone == vr) {
              focused_idx = clist->totalSize();
            }
            clist->append<OtohaMatrixFallbackWord>(this, OTOHA_MATRIX_ZONE_CHAR_ROWS, mi.col_idx,
                                                   vr, alt, comment);
          }
        }

        const int total = clist->totalSize();
        if (total > 0) {
          clist->setPageSize(total);
          // 矩阵界面零数字序号噪点
          clist->setLabels(std::vector<std::string>(static_cast<size_t>(total), ""));
          clist->setPage(0);
          if (focused_idx >= 0 && focused_idx < total) {
            clist->setGlobalCursorIndex(focused_idx);
          }
          panel.setCandidateList(std::move(clist));
        }

        fcitx::Text aux_down;
        aux_down.append("↑↓ 移动 · ←→ 换列 · Enter 锁左刷右 · Space 选定上屏 · Esc 收起",
                        fcitx::TextFormatFlag::NoFlag);
        panel.setAuxDown(aux_down);
      }
      ic->updatePreedit();
      ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
      return;
    }
  }

  auto clist = std::make_unique<fcitx::CommonCandidateList>();
  const int page_size =
      (sum.page_size > 0) ? static_cast<int>(std::clamp<size_t>(sum.page_size, 1, 9))
                          : std::clamp(cfg_.candidate_page_size, 3, 9);
  clist->setPageSize(page_size);
  std::vector<std::string> labels;
  labels.reserve(static_cast<size_t>(page_size));
  for (int i = 1; i <= page_size; ++i) {
    labels.push_back(std::to_string(i) + " ");
  }
  clist->setLabels(labels);
  clist->setLayoutHint(fcitx::CandidateLayoutHint::Horizontal);
  clist->setCursorPositionAfterPaging(fcitx::CursorPositionAfterPaging::ResetToFirst);

  for (size_t i = 0; i < sum.candidates_len; ++i) {
    OtohaFsmCandidateView cv{};
    if (!otoha_fsm_candidate_at(st->fsm_, i, &cv)) continue;
    const std::string text = viewToString(cv.text);
    const std::string comment = viewToString(cv.comment);
    if (sum.readonly_notice) {
      if constexpr (std::is_constructible_v<fcitx::DisplayOnlyCandidateWord, fcitx::Text,
                                            fcitx::Text>) {
        clist->append<fcitx::DisplayOnlyCandidateWord>(fcitx::Text(text), fcitx::Text(comment));
      } else {
        auto word = std::make_unique<fcitx::DisplayOnlyCandidateWord>(fcitx::Text(text));
        if (!comment.empty() && !trySetCandidateCommentRuntime(word.get(), comment)) {
          fcitx::Text merged(text);
          merged.append(" " + comment, fcitx::TextFormatFlag::NoFlag);
          word = std::make_unique<fcitx::DisplayOnlyCandidateWord>(std::move(merged));
        }
        clist->append(std::move(word));
      }
    } else {
      clist->append<OtohaCandidateWord>(this, i, text, comment, cv.underline_bytes,
                                        cfg_.candidate_underline);
    }
  }
  if (!clist->empty()) {
    const int total = clist->totalSize();
    const int sel = (total > 0) ? std::min<int>(static_cast<int>(sum.selected_idx), total - 1) : 0;
    const int page = (page_size > 0) ? (sel / page_size) : 0;
    clist->setPage(page);
    clist->setGlobalCursorIndex(sel);
    panel.setCandidateList(std::move(clist));
  }

  ic->updatePreedit();
  ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

}  // namespace otoha::fcitx5_addon

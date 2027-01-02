// Otoha Fcitx5 流畅候选框主控制器：桥接 Fcitx5 InputPanel、StudioUiPrefs 热同步与双后端调度。
// 许可证：GPL-3.0-or-later
#include "otoha_ui.h"

#include "otoha_matrix_bridge.h"

#ifdef OTOHA_UI_ENABLE_WAYLAND
#include "wayland_backend.h"
#endif
#ifdef OTOHA_UI_ENABLE_XCB
#include "xcb_backend.h"
#endif
#ifdef OTOHA_UI_ENABLE_NOTIFICATIONITEM
#include <notificationitem_public.h>
#endif

#include <fcitx-utils/log.h>
#include <fcitx-utils/textformatflags.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputpanel.h>
#include <fcitx/userinterfacemanager.h>

#include <dlfcn.h>
#include <link.h>
#include <sys/stat.h>

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <nlohmann/json.hpp>
#include <vector>

namespace otoha::fcitx5_ui {

uint64_t monotonicNowMs() {
  struct timespec ts{};
  ::clock_gettime(CLOCK_MONOTONIC, &ts);
  return static_cast<uint64_t>(ts.tv_sec) * 1000ULL +
         static_cast<uint64_t>(ts.tv_nsec) / 1000000ULL;
}

namespace {

/// 跨 Fcitx5 5.1.7+ ABI 读取候选词注释：编译期若含 `CandidateWord::comment()`（5.1.9+）直接调用，
/// 否则运行时通过 `dlsym` 动态探测 `libFcitx5Core`（确保 Ubuntu 24.04 产物在 5.1.9+ 仍完整渲染注释）。
template <typename WordT>
std::string readCandidateComment(const WordT& word) {
  if constexpr (requires(const WordT& w) { w.comment(); }) {
    return word.comment().toString();
  } else {
    using CommentFn = const fcitx::Text& (*)(const fcitx::CandidateWord*);
    static const CommentFn fn = []() -> CommentFn {
      void* sym = ::dlsym(RTLD_DEFAULT, "_ZNK5fcitx13CandidateWord7commentEv");
      return reinterpret_cast<CommentFn>(sym);
    }();
    return fn ? fn(&word).toString() : std::string{};
  }
}

std::string resolveStudioUiPrefsPath() {
  if (const char* xdg = std::getenv("XDG_CONFIG_HOME"); xdg && *xdg) {
    return std::string(xdg) + "/otoha/studio_ui.json";
  }
  if (const char* home = std::getenv("HOME"); home && *home) {
    return std::string(home) + "/.config/otoha/studio_ui.json";
  }
  return {};
}

/// 在进程已加载的共享库中定位 `libotoha.so` 路径（兼容 RTLD_LOCAL 插件加载隔离）。
std::string findLoadedOtohaEnginePath() {
  std::string found;
  ::dl_iterate_phdr(
      [](dl_phdr_info* info, size_t, void* data) -> int {
        if (!info || !info->dlpi_name || !info->dlpi_name[0]) return 0;
        const char* path = info->dlpi_name;
        const char* slash = std::strrchr(path, '/');
        const char* base = slash ? (slash + 1) : path;
        if (std::strcmp(base, "libotoha.so") == 0) {
          *static_cast<std::string*>(data) = path;
          return 1;
        }
        return 0;
      },
      &found);
  return found;
}

/// 展平 fcitx::Text 并提取第一段带 Underline 标记的 UTF-8 字节区间（用于绘制神经预测下划线）。
void flattenTextWithUnderline(const fcitx::Text& text, std::string& out_str,
                              size_t& out_ul_start, size_t& out_ul_end) {
  out_str.clear();
  out_ul_start = 0;
  out_ul_end = 0;
  bool found_ul = false;
  for (size_t i = 0; i < text.size(); ++i) {
    const size_t seg_start = out_str.size();
    out_str += text.stringAt(i);
    const size_t seg_end = out_str.size();
    if (text.formatAt(i).test(fcitx::TextFormatFlag::Underline)) {
      if (!found_ul) {
        out_ul_start = seg_start;
        out_ul_end = seg_end;
        found_ul = true;
      } else if (seg_start == out_ul_end) {
        out_ul_end = seg_end;
      }
    }
  }
}

}  // namespace

struct OtohaUI::MatrixBridgeState {
  OtohaBridgeIsActiveFn is_active = nullptr;
  OtohaBridgeInfoFn info = nullptr;
  OtohaBridgeChunkAtFn chunk_at = nullptr;
  OtohaBridgeChunkAltAtFn chunk_alt_at = nullptr;
  OtohaBridgeColAtFn col_at = nullptr;
  OtohaBridgeColAltAtFn col_alt_at = nullptr;
  OtohaBridgeClickCellFn click_cell = nullptr;
  OtohaBridgeScrollColFn scroll_col = nullptr;
  OtohaBridgeMoveColFn move_col = nullptr;
  OtohaBridgeGhostPunctFn ghost_punct = nullptr;
  void* dl_handle = nullptr;
  bool resolved = false;

  ~MatrixBridgeState() {
    if (dl_handle) {
      ::dlclose(dl_handle);
      dl_handle = nullptr;
    }
  }
};

OtohaUI::OtohaUI(fcitx::Instance* instance)
    : bridge_(std::make_unique<MatrixBridgeState>()),
      instance_(instance),
      renderer_(otoha_ui_new()),
      studio_prefs_path_(resolveStudioUiPrefsPath()) {
  reloadStudioPrefsIfChanged(true);
  power_sample_ = power_monitor_.sample();
  if (renderer_) {
    applyRendererConfig(last_scale_factor_, last_max_logical_w_);
  }
  FCITX_INFO() << "otohaui: power monitor laptop="
               << (power_sample_.is_laptop ? "true" : "false")
               << " source=" << powerSourceKindName(power_sample_.source)
               << " level=" << powerPerformanceLevelName(power_sample_.level)
               << " motion_tier=" << motionTierName(effectiveMotionTier());

#ifdef OTOHA_UI_ENABLE_WAYLAND
  wayland_ = std::make_unique<WaylandBackend>(this);
#endif
#ifdef OTOHA_UI_ENABLE_XCB
  xcb_ = std::make_unique<XcbBackend>(this);
#endif
  initialized_ = true;

  // 监听上屏事件：KWin Wayland 的 zwp_input_panel_v1 会随上屏后的新光标瞬移，
  // 仅记录对应 InputContext 的最近上屏时间戳，避免跨窗口切换误抑制淡出。
  auto on_commit = [this](fcitx::Event& ev) {
    auto* ic = static_cast<fcitx::InputContextEvent&>(ev).inputContext();
    last_commit_ms_ = monotonicNowMs();
    last_commit_ic_ = ic ? ic->watch() : fcitx::TrackableObjectReference<fcitx::InputContext>{};
  };
  commit_handler_ = instance_->watchEvent(
      fcitx::EventType::InputContextCommitString, fcitx::EventWatcherPhase::Default, on_commit);
  commit_cursor_handler_ = instance_->watchEvent(
      fcitx::EventType::InputContextCommitStringWithCursor, fcitx::EventWatcherPhase::Default,
      on_commit);

  // 轻量 2 秒周期 stat() 监听 studio_ui.json 变更，并在笔记本自动动效模式下轮询电源档位
  prefs_watch_timer_ = instance_->eventLoop().addTimeEvent(
      CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + 2000000ULL, 200000ULL,
      [this](fcitx::EventSourceTime* ev, uint64_t) {
        const bool was_enabled = settings_.enabled;
        const bool prefs_changed = reloadStudioPrefsIfChanged(false);
        bool tier_changed = false;
        if (settings_.motion_mode == UiMotionMode::Auto && power_monitor_.isLaptop()) {
          const uint8_t prev_tier = effectiveMotionTier();
          const PowerSample next_sample = power_monitor_.sample();
          if (next_sample != power_sample_) {
            power_sample_ = next_sample;
            const uint8_t next_tier = effectiveMotionTier();
            if (next_tier != prev_tier) {
              tier_changed = true;
              FCITX_INFO() << "otohaui: motion tier switched "
                           << motionTierName(prev_tier) << " -> " << motionTierName(next_tier)
                           << " (source=" << powerSourceKindName(power_sample_.source)
                           << ", level=" << powerPerformanceLevelName(power_sample_.level) << ")";
            }
          }
        }
        if (prefs_changed || tier_changed) {
          if (was_enabled != settings_.enabled) {
            notifyAvailabilityChanged();
          } else if (!suspended_ && last_ic_.isValid()) {
            update(fcitx::UserInterfaceComponent::InputPanel, last_ic_.get());
          } else if (renderer_) {
            applyRendererConfig(last_scale_factor_, last_max_logical_w_);
          }
        }
        ev->setNextInterval(2000000ULL);
        ev->setOneShot();
        return true;
      });
#ifdef OTOHA_BUILD_VERSION
  FCITX_INFO() << "otohaui: Fluent 2 animated candidate UI initialized (v"
               << OTOHA_BUILD_VERSION << ")";
#endif
}

OtohaUI::~OtohaUI() {
  prefs_watch_timer_.reset();
  commit_handler_.reset();
  commit_cursor_handler_.reset();
  hideAllBackends();
#ifdef OTOHA_UI_ENABLE_WAYLAND
  wayland_.reset();
#endif
#ifdef OTOHA_UI_ENABLE_XCB
  xcb_.reset();
#endif
  if (renderer_) {
    otoha_ui_free(renderer_);
    renderer_ = nullptr;
  }
}

bool OtohaUI::reloadStudioPrefsIfChanged(bool force) {
  if (studio_prefs_path_.empty()) return false;
  struct stat st{};
  const bool exists = (::stat(studio_prefs_path_.c_str(), &st) == 0);
  if (!exists) {
    if (!force && !studio_prefs_exists_) return false;
    studio_prefs_exists_ = false;
    studio_prefs_mtime_sec_ = 0;
    studio_prefs_mtime_nsec_ = 0;
    settings_ = UiSettings{};
    return true;
  }
  if (!force && studio_prefs_exists_ && st.st_mtim.tv_sec == studio_prefs_mtime_sec_ &&
      st.st_mtim.tv_nsec == studio_prefs_mtime_nsec_) {
    return false;
  }
  studio_prefs_exists_ = true;
  studio_prefs_mtime_sec_ = st.st_mtim.tv_sec;
  studio_prefs_mtime_nsec_ = st.st_mtim.tv_nsec;

  try {
    std::ifstream in(studio_prefs_path_);
    if (!in.is_open()) return false;
    const auto parsed = nlohmann::json::parse(in, nullptr, /*allow_exceptions=*/false);
    if (!parsed.is_object()) return false;

    UiSettings next;
    if (auto it = parsed.find("theme"); it != parsed.end() && it->is_string()) {
      next.studio_theme_light = (it->get_ref<const std::string&>() == "light");
    }
    if (auto it = parsed.find("fcitx5_fluent_ui_enabled");
        it != parsed.end() && it->is_boolean()) {
      next.enabled = it->get<bool>();
    }
    if (auto it = parsed.find("fcitx5_fluent_ui_theme"); it != parsed.end() && it->is_string()) {
      const auto& pref = it->get_ref<const std::string&>();
      if (pref == "dark") next.theme_pref = UiThemePref::Dark;
      else if (pref == "light") next.theme_pref = UiThemePref::Light;
      else next.theme_pref = UiThemePref::Auto;
    }
    if (auto it = parsed.find("fcitx5_fluent_ui_palette");
        it != parsed.end() && it->is_string()) {
      const auto& pal = it->get_ref<const std::string&>();
      next.palette = (pal == "sakura") ? UiPalette::Sakura : UiPalette::Otoha;
    }
    if (auto it = parsed.find("fcitx5_fluent_ui_font_size");
        it != parsed.end() && it->is_number()) {
      const float fs = it->get<float>();
      if (std::isfinite(fs)) {
        next.font_size_px = std::clamp(fs, 11.0f, 28.0f);
      }
    }
    bool motion_mode_parsed = false;
    if (auto it = parsed.find("fcitx5_fluent_ui_motion_mode");
        it != parsed.end() && it->is_string()) {
      const auto& mode = it->get_ref<const std::string&>();
      if (mode == "auto") {
        next.motion_mode = UiMotionMode::Auto;
        motion_mode_parsed = true;
      } else if (mode == "full") {
        next.motion_mode = UiMotionMode::Full;
        motion_mode_parsed = true;
      } else if (mode == "reduced") {
        next.motion_mode = UiMotionMode::Reduced;
        motion_mode_parsed = true;
      }
    }
    if (!motion_mode_parsed) {
      if (auto it = parsed.find("fcitx5_fluent_ui_reduced_motion");
          it != parsed.end() && it->is_boolean() && it->get<bool>()) {
        next.motion_mode = UiMotionMode::Reduced;
      } else {
        next.motion_mode = UiMotionMode::Auto;
      }
    }
    settings_ = next;
    return true;
  } catch (...) {
    return false;
  }
}

uint8_t OtohaUI::effectiveMotionTier() const {
  return resolveEffectiveMotionTier(settings_.motion_mode, power_sample_);
}

void OtohaUI::reloadConfig() {
  const bool was_enabled = settings_.enabled;
  reloadStudioPrefsIfChanged(true);
  if (settings_.motion_mode == UiMotionMode::Auto && power_monitor_.isLaptop()) {
    power_sample_ = power_monitor_.sample();
  }
  if (was_enabled != settings_.enabled) {
    notifyAvailabilityChanged();
  } else if (renderer_) {
    applyRendererConfig(last_scale_factor_, last_max_logical_w_);
  }
}

bool OtohaUI::available() {
  if (reloadStudioPrefsIfChanged(false) && settings_.motion_mode == UiMotionMode::Auto &&
      power_monitor_.isLaptop()) {
    power_sample_ = power_monitor_.sample();
  }
  if (!settings_.enabled) return false;
  bool any_backend = false;
#ifdef OTOHA_UI_ENABLE_WAYLAND
  if (wayland_ && wayland_->hasAnyOverlaySupport()) any_backend = true;
#endif
#ifdef OTOHA_UI_ENABLE_XCB
  if (xcb_ && xcb_->hasAnySupport()) any_backend = true;
#endif
  return any_backend;
}

void OtohaUI::notifyAvailabilityChanged() {
  if (initialized_ && instance_) {
    instance_->userInterfaceManager().updateAvailability();
  }
}

void OtohaUI::resume() {
  suspended_ = false;
  FCITX_INFO() << "otohaui: Fluent 2 animated candidate UI resumed";
#ifdef OTOHA_UI_ENABLE_NOTIFICATIONITEM
  // notificationitem 为 OnDemand=True，在 loadAddons 完成后的 resume() 中按需加载并启用托盘图标
  if (auto* ni = instance_->addonManager().addon("notificationitem", true)) {
    ni->call<fcitx::INotificationItem::enable>();
  }
#endif
}

void OtohaUI::suspend() {
  suspended_ = true;
  matrix_mode_active_ = false;
  last_ic_.unwatch();
  last_display_.clear();
  if (renderer_) {
    otoha_ui_reset_immediate(renderer_);
  }
  hideAllBackends();
  FCITX_INFO() << "otohaui: Fluent 2 animated candidate UI suspended";
#ifdef OTOHA_UI_ENABLE_NOTIFICATIONITEM
  if (auto* ni = instance_->addonManager().addon("notificationitem", false)) {
    ni->call<fcitx::INotificationItem::disable>();
  }
#endif
}

void OtohaUI::hideAllBackends() {
#ifdef OTOHA_UI_ENABLE_WAYLAND
  if (wayland_) wayland_->hideAll();
#endif
#ifdef OTOHA_UI_ENABLE_XCB
  if (xcb_) xcb_->hideAll();
#endif
}

void OtohaUI::applyRendererConfig(float scale_factor, uint32_t max_logical_w) {
  if (!renderer_) return;
  last_scale_factor_ = std::clamp(scale_factor, 0.75f, 4.0f);
  last_max_logical_w_ = max_logical_w;
  const uint8_t tier = effectiveMotionTier();
  OtohaUiConfig cfg{};
  cfg.theme = settings_.resolvedTheme();
  cfg.reduced_motion = (tier == OTOHA_UI_MOTION_TIER_REDUCED) ? 1 : 0;
  cfg.font_size_px = settings_.font_size_px;
  cfg.scale_factor = last_scale_factor_;
  cfg.max_logical_w = last_max_logical_w_;
  otoha_ui_set_config(renderer_, &cfg);
  otoha_ui_set_motion_tier(renderer_, tier);
}

bool OtohaUI::resolveMatrixBridge() {
  if (!bridge_) return false;
  if (bridge_->resolved) return true;

  auto lookup = [this](const char* sym) -> void* {
    if (void* p = ::dlsym(RTLD_DEFAULT, sym)) {
      return p;
    }
    if (!bridge_->dl_handle) {
      const std::string path = findLoadedOtohaEnginePath();
      if (!path.empty()) {
        bridge_->dl_handle = ::dlopen(path.c_str(), RTLD_NOLOAD | RTLD_LAZY);
      }
    }
    return bridge_->dl_handle ? ::dlsym(bridge_->dl_handle, sym) : nullptr;
  };

  bridge_->is_active = reinterpret_cast<OtohaBridgeIsActiveFn>(lookup(OTOHA_BRIDGE_SYM_IS_ACTIVE));
  bridge_->info = reinterpret_cast<OtohaBridgeInfoFn>(lookup(OTOHA_BRIDGE_SYM_INFO));
  bridge_->chunk_at = reinterpret_cast<OtohaBridgeChunkAtFn>(lookup(OTOHA_BRIDGE_SYM_CHUNK_AT));
  bridge_->chunk_alt_at =
      reinterpret_cast<OtohaBridgeChunkAltAtFn>(lookup(OTOHA_BRIDGE_SYM_CHUNK_ALT_AT));
  bridge_->col_at = reinterpret_cast<OtohaBridgeColAtFn>(lookup(OTOHA_BRIDGE_SYM_COL_AT));
  bridge_->col_alt_at =
      reinterpret_cast<OtohaBridgeColAltAtFn>(lookup(OTOHA_BRIDGE_SYM_COL_ALT_AT));
  bridge_->click_cell =
      reinterpret_cast<OtohaBridgeClickCellFn>(lookup(OTOHA_BRIDGE_SYM_CLICK_CELL));
  bridge_->scroll_col =
      reinterpret_cast<OtohaBridgeScrollColFn>(lookup(OTOHA_BRIDGE_SYM_SCROLL_COL));
  bridge_->move_col = reinterpret_cast<OtohaBridgeMoveColFn>(lookup(OTOHA_BRIDGE_SYM_MOVE_COL));
  // TODO(auto-punct-v1): 可选幽灵标点查询符号
  bridge_->ghost_punct =
      reinterpret_cast<OtohaBridgeGhostPunctFn>(lookup(OTOHA_BRIDGE_SYM_GHOST_PUNCT));

  bridge_->resolved = (bridge_->is_active && bridge_->info && bridge_->chunk_at &&
                       bridge_->chunk_alt_at && bridge_->col_at && bridge_->col_alt_at &&
                       bridge_->click_cell && bridge_->scroll_col);
  return bridge_->resolved;
}

bool OtohaUI::pushSnapshotFromInputContext(fcitx::InputContext* ic, float scale_factor,
                                           uint32_t max_logical_w, bool& out_has_content) {
  out_has_content = false;
  if (!renderer_) return false;
  const uint64_t now_ms = monotonicNowMs();

  if (!ic) {
    if (matrix_mode_active_) {
      OtohaUiMatrixState empty_m{};
      empty_m.preedit_cursor = -1;
      empty_m.visible = 0;
      otoha_ui_update_matrix(renderer_, &empty_m, now_ms);
      const bool vis = otoha_ui_measure_matrix(renderer_, now_ms).visible != 0;
      if (!vis) matrix_mode_active_ = false;
      return vis;
    }
    OtohaUiSnapshotInput empty{};
    empty.cursor_index = -1;
    empty.page_index = -1;
    empty.visible = 0;
    otoha_ui_update_snapshot(renderer_, &empty, now_ms);
    return otoha_ui_measure(renderer_, now_ms).visible != 0;
  }

  const auto& panel = ic->inputPanel();
  const std::string preedit_str = panel.preedit().toString();
  const int32_t preedit_cursor = panel.preedit().cursor();
  const std::string aux_up_str = panel.auxUp().toString();
  const std::string aux_down_str = panel.auxDown().toString();

  // 二维多粒度词组修订矩阵激活态：通过同进程 dlsym 零拷贝读取 OtohaEngine 状态送入渲染器
  const bool is_otoha_im = (instance_ && instance_->inputMethod(ic) == "otoha");
  if (is_otoha_im && resolveMatrixBridge() && bridge_->is_active(ic)) {
    OtohaBridgeMatrixInfo mi{};
    if (bridge_->info(ic, &mi) && mi.active && mi.col_count > 0) {
      std::vector<std::vector<OtohaUiUtf8Slice>> chunk_alts(mi.chunk_count);
      std::vector<OtohaUiMatrixChunk> ffi_chunks;
      ffi_chunks.reserve(mi.chunk_count);
      for (size_t i = 0; i < mi.chunk_count; ++i) {
        OtohaBridgeMatrixChunk ch{};
        if (!bridge_->chunk_at(ic, i, &ch)) continue;
        chunk_alts[i].reserve(ch.alt_words_len);
        for (size_t r = 0; r < ch.alt_words_len; ++r) {
          const OtohaBridgeStrView alt = bridge_->chunk_alt_at(ic, i, r);
          chunk_alts[i].push_back(OtohaUiUtf8Slice{alt.ptr, alt.len});
        }
        OtohaUiMatrixChunk item{};
        item.col_start = static_cast<uint32_t>(ch.col_start);
        item.col_end = static_cast<uint32_t>(ch.col_end);
        item.current_text_ptr = ch.current_text.ptr;
        item.current_text_len = ch.current_text.len;
        item.min_margin = ch.min_margin;
        item.pinned = ch.pinned ? 1 : 0;
        item.explicit_pin = ch.explicit_pin ? 1 : 0;
        item.alt_words = chunk_alts[i].empty() ? nullptr : chunk_alts[i].data();
        item.alt_word_count = chunk_alts[i].size();
        ffi_chunks.push_back(item);
      }

      std::vector<std::vector<OtohaUiUtf8Slice>> col_alts(mi.col_count);
      std::vector<OtohaUiMatrixCharCol> ffi_cols;
      ffi_cols.reserve(mi.col_count);
      for (size_t c = 0; c < mi.col_count; ++c) {
        OtohaBridgeMatrixCol col{};
        if (!bridge_->col_at(ic, c, &col)) continue;
        col_alts[c].reserve(col.alt_chars_len);
        for (size_t r = 0; r < col.alt_chars_len; ++r) {
          const OtohaBridgeStrView alt = bridge_->col_alt_at(ic, c, r);
          col_alts[c].push_back(OtohaUiUtf8Slice{alt.ptr, alt.len});
        }
        OtohaUiMatrixCharCol item{};
        item.col_idx = static_cast<uint32_t>(col.col_idx);
        item.current_char_ptr = col.current_char.ptr;
        item.current_char_len = col.current_char.len;
        item.margin = col.margin;
        item.pinned = col.pinned ? 1 : 0;
        item.scroll_offset = static_cast<uint32_t>(col.scroll_offset);
        item.alt_chars = col_alts[c].empty() ? nullptr : col_alts[c].data();
        item.alt_char_count = col_alts[c].size();
        ffi_cols.push_back(item);
      }

      // TODO(auto-punct-v1): 可选句末幽灵标点 UTF-8 覆盖
      OtohaBridgeStrView ghost{nullptr, 0};
      if (mi.auto_punct_ghost_enabled && bridge_->ghost_punct) {
        ghost = bridge_->ghost_punct(ic);
      }

      applyRendererConfig(scale_factor, max_logical_w);
      if (!matrix_mode_active_) {
        otoha_ui_set_hover_at(renderer_, -1, now_ms);
      }

      OtohaUiMatrixState mstate{};
      mstate.preedit_ptr = preedit_str.data();
      mstate.preedit_len = preedit_str.size();
      mstate.preedit_cursor = preedit_str.empty() ? -1 : preedit_cursor;
      mstate.aux_up_ptr = aux_up_str.data();
      mstate.aux_up_len = aux_up_str.size();
      mstate.ghost_punct_ptr = (ghost.ptr && ghost.len > 0) ? ghost.ptr : nullptr;
      mstate.ghost_punct_len = (ghost.ptr && ghost.len > 0) ? ghost.len : 0;
      mstate.chunks = ffi_chunks.empty() ? nullptr : ffi_chunks.data();
      mstate.chunk_count = ffi_chunks.size();
      mstate.char_cols = ffi_cols.empty() ? nullptr : ffi_cols.data();
      mstate.char_col_count = ffi_cols.size();
      mstate.word_row_count = static_cast<uint32_t>(mi.word_row_count);
      mstate.visible_char_rows = 4u;
      mstate.focus_zone = mi.zone;
      mstate.focus_col_idx = static_cast<uint32_t>(mi.col_idx);
      mstate.focus_row_in_zone = static_cast<uint32_t>(mi.row_in_zone);
      mstate.low_margin_threshold = mi.low_margin_threshold;
      mstate.visible = 1;

      out_has_content = true;
      matrix_mode_active_ = true;
      otoha_ui_update_matrix(renderer_, &mstate, now_ms);
      return otoha_ui_measure_matrix(renderer_, now_ms).visible != 0;
    }
  }

  // 从矩阵态平滑切回单行候选框：清空矩阵悬停态并直接推送单行快照
  if (matrix_mode_active_) {
    OtohaUiMatrixHit empty_hit{};
    otoha_ui_matrix_set_hover_at(renderer_, &empty_hit, now_ms);
    matrix_mode_active_ = false;
  }

  auto clist = panel.candidateList();
  bool has_prev = false;
  bool has_next = false;
  int32_t cursor_idx = -1;
  int32_t page_idx = -1;

  struct CandOwned {
    std::string label;
    std::string text;
    std::string comment;
    size_t ul_start = 0;
    size_t ul_end = 0;
  };
  std::vector<CandOwned> owned;
  std::vector<OtohaUiCandidateInput> ffi_cands;

  if (clist && !clist->empty()) {
    cursor_idx = clist->cursorIndex();
    if (auto* pageable = clist->toPageable()) {
      has_prev = pageable->hasPrev();
      has_next = pageable->hasNext();
      page_idx = pageable->currentPage();
    }
    const int n = std::min(clist->size(), 32);
    owned.reserve(static_cast<size_t>(n));
    ffi_cands.reserve(static_cast<size_t>(n));
    for (int i = 0; i < n; ++i) {
      const auto& word = clist->candidate(i);
      if (word.isPlaceHolder()) continue;
      CandOwned item;
      item.label = clist->label(i).toString();
      flattenTextWithUnderline(word.text(), item.text, item.ul_start, item.ul_end);
      item.comment = readCandidateComment(word);
      owned.push_back(std::move(item));
    }
    for (const auto& item : owned) {
      ffi_cands.push_back(OtohaUiCandidateInput{
          .label_ptr = item.label.data(),
          .label_len = item.label.size(),
          .text_ptr = item.text.data(),
          .text_len = item.text.size(),
          .comment_ptr = item.comment.data(),
          .comment_len = item.comment.size(),
          .underline_start = item.ul_start,
          .underline_end = item.ul_end,
      });
    }
  }

  applyRendererConfig(scale_factor, max_logical_w);

  const bool visible =
      !preedit_str.empty() || !aux_up_str.empty() || !aux_down_str.empty() || !ffi_cands.empty();
  out_has_content = visible;

  OtohaUiSnapshotInput snap{};
  snap.preedit_ptr = preedit_str.data();
  snap.preedit_len = preedit_str.size();
  snap.preedit_cursor = preedit_str.empty() ? -1 : preedit_cursor;
  snap.aux_up_ptr = aux_up_str.data();
  snap.aux_up_len = aux_up_str.size();
  snap.aux_down_ptr = aux_down_str.data();
  snap.aux_down_len = aux_down_str.size();
  snap.candidates = ffi_cands.empty() ? nullptr : ffi_cands.data();
  snap.candidate_count = ffi_cands.size();
  snap.cursor_index = cursor_idx;
  snap.page_index = page_idx;
  snap.has_prev_page = has_prev ? 1 : 0;
  snap.has_next_page = has_next ? 1 : 0;
  snap.visible = visible ? 1 : 0;

  // TODO(auto-punct-v1): 单行态可选句末幽灵标点覆盖
  if (is_otoha_im && resolveMatrixBridge() && bridge_->ghost_punct) {
    const OtohaBridgeStrView ghost = bridge_->ghost_punct(ic);
    otoha_ui_set_ghost_punct(renderer_, ghost.ptr, ghost.len);
  } else {
    otoha_ui_set_ghost_punct(renderer_, nullptr, 0);
  }

  otoha_ui_update_snapshot(renderer_, &snap, now_ms);
  return otoha_ui_measure(renderer_, now_ms).visible != 0;
}

void OtohaUI::update(fcitx::UserInterfaceComponent component, fcitx::InputContext* ic) {
  if (suspended_ || component != fcitx::UserInterfaceComponent::InputPanel) {
    return;
  }

  if (reloadStudioPrefsIfChanged(false) && settings_.motion_mode == UiMotionMode::Auto &&
      power_monitor_.isLaptop()) {
    power_sample_ = power_monitor_.sample();
  }
  if (!settings_.enabled) {
    matrix_mode_active_ = false;
    if (renderer_) otoha_ui_reset_immediate(renderer_);
    hideAllBackends();
    notifyAvailabilityChanged();
    return;
  }

  if (!ic) {
    last_ic_.unwatch();
    bool has_content = false;
    const bool still_drawing = pushSnapshotFromInputContext(nullptr, 1.0f, 0, has_content);
    if (!still_drawing) {
      hideAllBackends();
      return;
    }
    // 失焦触发 75ms 极短淡出时沿原显示后端把退场帧播完并自动收尾销毁（冻结坐标）
    if (!last_display_.empty()) {
#ifdef OTOHA_UI_ENABLE_WAYLAND
      if (wayland_ && wayland_->supportsDisplay(last_display_)) {
        wayland_->present(last_display_, true);
        return;
      }
#endif
#ifdef OTOHA_UI_ENABLE_XCB
      if (xcb_ && xcb_->supportsDisplay(last_display_)) {
        xcb_->present(last_display_, nullptr, true, /*freeze_pos=*/true);
        return;
      }
#endif
    }
    hideAllBackends();
    return;
  }

  last_ic_ = ic->watch();
  const std::string display = ic->display();
  last_display_ = display;

#ifdef OTOHA_UI_ENABLE_WAYLAND
  if (wayland_ && wayland_->supportsDisplay(display)) {
#ifdef OTOHA_UI_ENABLE_XCB
    if (xcb_) xcb_->hideAll();
#endif
    const float scale = wayland_->scaleFactorForDisplay(display);
    bool has_content = false;
    bool still_drawing = pushSnapshotFromInputContext(ic, scale, 0, has_content);
    if (!has_content && still_drawing) {
      const uint64_t now_ms = monotonicNowMs();
      // 若同一 InputContext 刚刚发生上屏（<=120ms），KWin 会立刻把 overlay panel 瞬移到新光标处，
      // 此时跳过淡出立刻隐去，彻底消除上屏位置割裂；跨窗口或 Esc/退格清空等场景照常淡出。
      if (last_commit_ms_ > 0 && last_commit_ic_.isValid() && last_commit_ic_.get() == ic &&
          now_ms - last_commit_ms_ <= 120ULL) {
        matrix_mode_active_ = false;
        if (renderer_) otoha_ui_reset_immediate(renderer_);
        still_drawing = false;
      }
    }
    wayland_->present(display, still_drawing);
    return;
  }
#endif

#ifdef OTOHA_UI_ENABLE_XCB
  if (xcb_ && xcb_->supportsDisplay(display)) {
#ifdef OTOHA_UI_ENABLE_WAYLAND
    if (wayland_) wayland_->hideAll();
#endif
    const float scale = xcb_->scaleFactorForDisplay(display);
    const uint32_t max_w = xcb_->maxLogicalWidthForDisplay(display);
    const uint64_t now_ms = monotonicNowMs();
    // 若同一 InputContext 刚刚发生上屏（<=120ms），标记本次可能触发的退场为 Commit 确认语义（极轻上浮）；
    // 若本次仍有新内容，渲染器会自动重置为默认 Cancel 语义。
    if (renderer_ && last_commit_ms_ > 0 && last_commit_ic_.isValid() &&
        last_commit_ic_.get() == ic && now_ms - last_commit_ms_ <= 120ULL) {
      otoha_ui_set_next_exit_reason(renderer_, OTOHA_UI_EXIT_COMMIT);
    }
    bool has_content = false;
    const bool still_drawing = pushSnapshotFromInputContext(ic, scale, max_w, has_content);
    // XCB 退场期间冻结窗口坐标，保证上屏后始终在原输入框位置原地淡出
    xcb_->present(display, ic, still_drawing, /*freeze_pos=*/!has_content);
    return;
  }
#endif

  hideAllBackends();
}

void OtohaUI::handlePointerHit(int32_t hit) {
  auto* ic = last_ic_.get();
  if (!ic) return;
  auto clist = ic->inputPanel().candidateList();
  if (!clist || clist->empty()) return;

  if (hit == -2 || hit == -3) {
    handlePointerScroll(hit == -3);
    return;
  }
  if (hit >= 0 && hit < clist->size()) {
    clist->candidate(hit).select(ic);
  }
}

void OtohaUI::handlePointerScroll(bool page_next) {
  auto* ic = last_ic_.get();
  if (!ic) return;
  auto clist = ic->inputPanel().candidateList();
  if (!clist) return;
  auto* pageable = clist->toPageable();
  if (!pageable) return;
  if (page_next && pageable->hasNext()) {
    pageable->next();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
  } else if (!page_next && pageable->hasPrev()) {
    pageable->prev();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
  }
}

OtohaUiFrameMetrics OtohaUI::measureCurrent(uint64_t now_ms) const {
  if (!renderer_) return OtohaUiFrameMetrics{};
  return matrix_mode_active_ ? otoha_ui_measure_matrix(renderer_, now_ms)
                             : otoha_ui_measure(renderer_, now_ms);
}

bool OtohaUI::renderCurrentBgra(uint64_t now_ms, uint8_t* dst_bgra, uint32_t width,
                                uint32_t height, uint32_t stride_bytes) const {
  if (!renderer_) return false;
  return matrix_mode_active_
             ? otoha_ui_render_matrix_bgra(renderer_, now_ms, dst_bgra, width, height, stride_bytes)
             : otoha_ui_render_bgra(renderer_, now_ms, dst_bgra, width, height, stride_bytes);
}

bool OtohaUI::handlePointerMotion(float logical_x, float logical_y) {
  if (!renderer_) return false;
  const uint64_t now_ms = monotonicNowMs();
  if (matrix_mode_active_) {
    const OtohaUiMatrixHit hit = otoha_ui_matrix_hit_test(renderer_, logical_x, logical_y);
    return otoha_ui_matrix_set_hover_at(renderer_, &hit, now_ms);
  }
  const int32_t hit = otoha_ui_hit_test(renderer_, logical_x, logical_y);
  return otoha_ui_set_hover_at(renderer_, hit, now_ms);
}

bool OtohaUI::handlePointerLeave() {
  if (!renderer_) return false;
  const uint64_t now_ms = monotonicNowMs();
  if (matrix_mode_active_) {
    OtohaUiMatrixHit empty{};
    return otoha_ui_matrix_set_hover_at(renderer_, &empty, now_ms);
  }
  return otoha_ui_set_hover_at(renderer_, -1, now_ms);
}

void OtohaUI::handlePointerClick(float logical_x, float logical_y, bool shift_held) {
  if (!renderer_) return;
  if (matrix_mode_active_) {
    auto* ic = last_ic_.get();
    if (!ic || !resolveMatrixBridge()) return;
    const OtohaUiMatrixHit hit = otoha_ui_matrix_hit_test(renderer_, logical_x, logical_y);
    switch (hit.kind) {
      case OTOHA_UI_MATRIX_HIT_HEADER_ROW0:
        (void)bridge_->click_cell(ic, OTOHA_UI_MATRIX_ZONE_HEADER_ROW0, hit.col_idx, 0,
                                  shift_held);
        break;
      case OTOHA_UI_MATRIX_HIT_WORD_CELL:
        (void)bridge_->click_cell(ic, OTOHA_UI_MATRIX_ZONE_WORD_ROWS, hit.col_idx,
                                  hit.row_in_zone, shift_held);
        break;
      case OTOHA_UI_MATRIX_HIT_CHAR_CELL:
        (void)bridge_->click_cell(ic, OTOHA_UI_MATRIX_ZONE_CHAR_ROWS, hit.col_idx,
                                  hit.row_in_zone, shift_held);
        break;
      case OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP:
        (void)bridge_->scroll_col(ic, hit.col_idx, -1);
        break;
      case OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN:
        (void)bridge_->scroll_col(ic, hit.col_idx, 1);
        break;
      case OTOHA_UI_MATRIX_HIT_VIEWPORT_PREV:
        if (bridge_->move_col) {
          (void)bridge_->move_col(ic, -1);
        }
        break;
      case OTOHA_UI_MATRIX_HIT_VIEWPORT_NEXT:
        if (bridge_->move_col) {
          (void)bridge_->move_col(ic, 1);
        }
        break;
      default:
        break;
    }
    return;
  }
  const int32_t hit = otoha_ui_hit_test(renderer_, logical_x, logical_y);
  if (hit != -1) {
    handlePointerHit(hit);
  }
}

void OtohaUI::handlePointerWheel(float logical_x, float logical_y, bool scroll_down) {
  if (!renderer_) return;
  if (matrix_mode_active_) {
    auto* ic = last_ic_.get();
    if (!ic || !resolveMatrixBridge()) return;
    const OtohaUiMatrixHit hit = otoha_ui_matrix_hit_test(renderer_, logical_x, logical_y);
    if (hit.kind == OTOHA_UI_MATRIX_HIT_CHAR_CELL ||
        hit.kind == OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP ||
        hit.kind == OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN) {
      (void)bridge_->scroll_col(ic, hit.col_idx, scroll_down ? 1 : -1);
    }
    return;
  }
  handlePointerScroll(scroll_down);
}

void OtohaUI::onBackendHidden() {
  (void)handlePointerLeave();
  matrix_mode_active_ = false;
}

}  // namespace otoha::fcitx5_ui

#ifdef FCITX_ADDON_FACTORY_V2_BACKWARDS
FCITX_ADDON_FACTORY_V2_BACKWARDS(otohaui, otoha::fcitx5_ui::OtohaUIFactory)
#else
FCITX_ADDON_FACTORY(otoha::fcitx5_ui::OtohaUIFactory);
#endif

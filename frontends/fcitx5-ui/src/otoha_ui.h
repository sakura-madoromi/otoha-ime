// Otoha Fcitx5 流畅候选框 UI 插件（继承 fcitx::UserInterface，桥接纯 Rust 渲染器与 Wayland/XCB）。
// 许可证：GPL-3.0-or-later
#pragma once

#include "otoha_ui_renderer.h"
#include "power_monitor.h"

#include <fcitx-utils/event.h>
#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/inputcontext.h>
#include <fcitx/instance.h>
#include <fcitx/userinterface.h>

#include <cstdint>
#include <ctime>
#include <memory>
#include <string>

namespace otoha::fcitx5_ui {

class WaylandBackend;
class XcbBackend;

enum class UiThemePref {
  Auto = 0,
  Dark = 1,
  Light = 2,
};

enum class UiPalette {
  Otoha = 0,
  Sakura = 1,
};

struct UiSettings {
  bool enabled = true;
  UiThemePref theme_pref = UiThemePref::Auto;
  UiPalette palette = UiPalette::Otoha;
  bool studio_theme_light = false;
  float font_size_px = 17.5f;
  UiMotionMode motion_mode = UiMotionMode::Auto;

  uint8_t resolvedTheme() const {
    const bool is_light =
        (theme_pref == UiThemePref::Light) ||
        (theme_pref == UiThemePref::Auto && studio_theme_light);
    if (palette == UiPalette::Sakura) {
      return is_light ? OTOHA_UI_THEME_SAKURA_LIGHT : OTOHA_UI_THEME_SAKURA_DARK;
    }
    return is_light ? OTOHA_UI_THEME_LIGHT : OTOHA_UI_THEME_DARK;
  }
};

uint64_t monotonicNowMs();

class OtohaUI final : public fcitx::UserInterface {
 public:
  explicit OtohaUI(fcitx::Instance* instance);
  ~OtohaUI() override;

  fcitx::Instance* instance() const { return instance_; }
  OtohaUiRenderer* renderer() const { return renderer_; }
  const UiSettings& settings() const { return settings_; }
  uint8_t effectiveMotionTier() const;

  bool available() override;
  void suspend() override;
  void resume() override;
  void update(fcitx::UserInterfaceComponent component, fcitx::InputContext* ic) override;
  void reloadConfig() override;

  /// 由后端在指针/滚轮事件触发后回调：hit >= 0 选词，-2 上一页，-3 下一页。
  void handlePointerHit(int32_t hit);
  void handlePointerScroll(bool page_next);

  /// 统一的单行 / 二维矩阵帧测算、光栅化与指针交互入口。
  bool isMatrixMode() const { return matrix_mode_active_; }
  OtohaUiFrameMetrics measureCurrent(uint64_t now_ms) const;
  bool renderCurrentBgra(uint64_t now_ms, uint8_t* dst_bgra, uint32_t width, uint32_t height,
                         uint32_t stride_bytes) const;
  bool handlePointerMotion(float logical_x, float logical_y);
  bool handlePointerLeave();
  void handlePointerClick(float logical_x, float logical_y, bool shift_held);
  void handlePointerWheel(float logical_x, float logical_y, bool scroll_down);
  void onBackendHidden();

  /// 后端可用性变化时通知 Fcitx5 UserInterfaceManager 重新仲裁（可无缝切回 classicui）。
  void notifyAvailabilityChanged();

  /// 向当前活跃输入上下文推送配置与缩放因子到 Rust 渲染器。
  void applyRendererConfig(float scale_factor, uint32_t max_logical_w = 0);

 private:
  bool reloadStudioPrefsIfChanged(bool force = false);
  bool resolveMatrixBridge();
  bool pushSnapshotFromInputContext(fcitx::InputContext* ic, float scale_factor,
                                    uint32_t max_logical_w, bool& out_has_content);
  void hideAllBackends();

  struct MatrixBridgeState;
  std::unique_ptr<MatrixBridgeState> bridge_;
  bool matrix_mode_active_ = false;

  fcitx::Instance* instance_ = nullptr;
  OtohaUiRenderer* renderer_ = nullptr;
  UiSettings settings_;
  PowerMonitor power_monitor_;
  PowerSample power_sample_;
  float last_scale_factor_ = 1.0f;
  uint32_t last_max_logical_w_ = 0;
  bool initialized_ = false;
  bool suspended_ = true;
  uint64_t last_commit_ms_ = 0;
  fcitx::TrackableObjectReference<fcitx::InputContext> last_commit_ic_;
  std::string studio_prefs_path_;
  std::string last_display_;
  std::time_t studio_prefs_mtime_sec_ = 0;
  long studio_prefs_mtime_nsec_ = 0;
  bool studio_prefs_exists_ = false;

  fcitx::TrackableObjectReference<fcitx::InputContext> last_ic_;
  std::unique_ptr<fcitx::EventSourceTime> prefs_watch_timer_;
  std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>> commit_handler_;
  std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>> commit_cursor_handler_;

#ifdef OTOHA_UI_ENABLE_WAYLAND
  std::unique_ptr<WaylandBackend> wayland_;
#endif
#ifdef OTOHA_UI_ENABLE_XCB
  std::unique_ptr<XcbBackend> xcb_;
#endif
};

class OtohaUIFactory final : public fcitx::AddonFactory {
 public:
  fcitx::AddonInstance* create(fcitx::AddonManager* manager) override {
    return new OtohaUI(manager->instance());
  }
};

}  // namespace otoha::fcitx5_ui

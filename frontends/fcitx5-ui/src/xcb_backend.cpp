// XCB 32-bit ARGB 透明浮窗渲染后端（覆盖 X11 会话与 XWayland 应用）。
// SPDX-License-Identifier: GPL-3.0-or-later
// XCB 浮窗属性（_NET_WM_WINDOW_TYPE_COMBO、_XEMBED_INFO、XCB_STACK_MODE_ABOVE 与位重力）参考自
// Fcitx5 classicui (Copyright (C) 2016-2017 CSSlayer <wengxt@gmail.com>, LGPL-2.1-or-later)。
#include "xcb_backend.h"
#include "otoha_ui.h"

#include <xcb_public.h>
#include <fcitx-utils/event.h>
#include <fcitx-utils/log.h>
#include <unistd.h>
#include <xcb/xcb.h>
#include <xcb/xcb_ewmh.h>
#ifdef OTOHA_UI_ENABLE_XCB_RANDR
#include <xcb/randr.h>
#endif

#include <algorithm>
#include <cctype>
#include <climits>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string>
#include <unordered_map>
#include <vector>

namespace otoha::fcitx5_ui {

namespace {

xcb_visualid_t findArgb32Visual(xcb_screen_t* screen) {
  if (!screen) return XCB_NONE;
  xcb_depth_iterator_t depth_it = xcb_screen_allowed_depths_iterator(screen);
  for (; depth_it.rem; xcb_depth_next(&depth_it)) {
    if (depth_it.data->depth != 32) continue;
    xcb_visualtype_iterator_t vis_it = xcb_depth_visuals_iterator(depth_it.data);
    for (; vis_it.rem; xcb_visualtype_next(&vis_it)) {
      if (vis_it.data->_class == XCB_VISUAL_CLASS_TRUE_COLOR) {
        return vis_it.data->visual_id;
      }
    }
  }
  return XCB_NONE;
}

xcb_screen_t* screenAt(xcb_connection_t* conn, int screen_num) {
  const xcb_setup_t* setup = xcb_get_setup(conn);
  if (!setup) return nullptr;
  xcb_screen_iterator_t it = xcb_setup_roots_iterator(setup);
  for (int i = 0; it.rem; ++i, xcb_screen_next(&it)) {
    if (i == screen_num) return it.data;
  }
  return nullptr;
}

/// 读取 X11 根窗口 RESOURCE_MANAGER 中的 Xft.dpi（96 DPI 返回精确 1.0f；高分屏自动缩放）。
float queryXftScaleFactor(xcb_connection_t* conn, xcb_screen_t* screen) {
  if (!conn || !screen) return 1.0f;
  auto cookie = xcb_get_property(conn, 0, screen->root, XCB_ATOM_RESOURCE_MANAGER, XCB_ATOM_STRING,
                                 0, 16384);
  auto* reply = xcb_get_property_reply(conn, cookie, nullptr);
  if (!reply) return 1.0f;
  const int len = xcb_get_property_value_length(reply);
  const char* raw = static_cast<const char*>(xcb_get_property_value(reply));
  float scale = 1.0f;
  if (raw && len > 0) {
    std::string text(raw, static_cast<size_t>(len));
    size_t pos = 0;
    while (pos < text.size()) {
      size_t eol = text.find('\n', pos);
      if (eol == std::string::npos) eol = text.size();
      std::string_view line(text.data() + pos, eol - pos);
      while (!line.empty() && std::isspace(static_cast<unsigned char>(line.front()))) {
        line.remove_prefix(1);
      }
      constexpr std::string_view kKey = "Xft.dpi";
      if (line.rfind(kKey, 0) == 0) {
        std::string_view val = line.substr(kKey.size());
        while (!val.empty() && std::isspace(static_cast<unsigned char>(val.front()))) {
          val.remove_prefix(1);
        }
        if (!val.empty() && val.front() == ':') {
          val.remove_prefix(1);
          while (!val.empty() && std::isspace(static_cast<unsigned char>(val.front()))) {
            val.remove_prefix(1);
          }
          std::string num_str(val);
          char* end = nullptr;
          const float dpi = std::strtof(num_str.c_str(), &end);
          if (end != num_str.c_str() && std::isfinite(dpi) && dpi >= 72.0f && dpi <= 384.0f) {
            scale = std::clamp(dpi / 96.0f, 0.75f, 4.0f);
          }
          break;
        }
      }
      pos = eol + 1;
    }
  }
  std::free(reply);
  return scale;
}

/// 实时查询 X11 根窗口几何尺寸，避免 xcb_get_setup 缓存值在 XWayland/RandR 分辨率或缩放变更后过期。
void queryRootGeometry(xcb_connection_t* conn, xcb_screen_t* screen, int32_t& out_w,
                       int32_t& out_h) {
  if (!screen) return;
  out_w = static_cast<int32_t>(screen->width_in_pixels);
  out_h = static_cast<int32_t>(screen->height_in_pixels);
  if (!conn) return;
  auto cookie = xcb_get_geometry(conn, screen->root);
  if (auto* reply = xcb_get_geometry_reply(conn, cookie, nullptr)) {
    if (reply->width > 0 && reply->height > 0) {
      out_w = static_cast<int32_t>(reply->width);
      out_h = static_cast<int32_t>(reply->height);
    }
    std::free(reply);
  }
}

/// 查询当前 X11/XWayland 活跃显示器的刷新率（Hz，钳制 60..=165；无 RandR 扩展或失败时回退 60）。
uint32_t queryRefreshRateHz(xcb_connection_t* conn, xcb_screen_t* screen) {
#ifdef OTOHA_UI_ENABLE_XCB_RANDR
  if (!conn || !screen) return 60u;
  const xcb_query_extension_reply_t* ext = xcb_get_extension_data(conn, &xcb_randr_id);
  if (!ext || !ext->present) return 60u;

  auto res_cookie = xcb_randr_get_screen_resources_current(conn, screen->root);
  auto* res = xcb_randr_get_screen_resources_current_reply(conn, res_cookie, nullptr);
  if (!res) return 60u;

  std::unordered_map<xcb_randr_mode_t, double> mode_hz;
  const int mode_len = xcb_randr_get_screen_resources_current_modes_length(res);
  const auto* modes = xcb_randr_get_screen_resources_current_modes(res);
  if (modes && mode_len > 0) {
    mode_hz.reserve(static_cast<size_t>(mode_len));
    for (int i = 0; i < mode_len; ++i) {
      const auto& m = modes[i];
      double vtotal = static_cast<double>(m.vtotal);
      if (m.mode_flags & XCB_RANDR_MODE_FLAG_DOUBLE_SCAN) vtotal *= 2.0;
      if (m.mode_flags & XCB_RANDR_MODE_FLAG_INTERLACE) vtotal *= 0.5;
      if (m.dot_clock > 0 && m.htotal > 0 && vtotal > 0.0) {
        const double hz =
            static_cast<double>(m.dot_clock) / (static_cast<double>(m.htotal) * vtotal);
        if (std::isfinite(hz) && hz >= 30.0 && hz <= 480.0) {
          mode_hz[m.id] = hz;
        }
      }
    }
  }

  double best_hz = 0.0;
  const int crtc_len = xcb_randr_get_screen_resources_current_crtcs_length(res);
  const auto* crtcs = xcb_randr_get_screen_resources_current_crtcs(res);
  if (crtcs && crtc_len > 0) {
    std::vector<xcb_randr_get_crtc_info_cookie_t> cookies;
    cookies.reserve(static_cast<size_t>(crtc_len));
    for (int i = 0; i < crtc_len; ++i) {
      cookies.push_back(xcb_randr_get_crtc_info(conn, crtcs[i], res->config_timestamp));
    }
    for (const auto& ck : cookies) {
      if (auto* ci = xcb_randr_get_crtc_info_reply(conn, ck, nullptr)) {
        if (ci->mode != XCB_NONE && ci->num_outputs > 0) {
          if (auto it = mode_hz.find(ci->mode); it != mode_hz.end()) {
            best_hz = std::max(best_hz, it->second);
          }
        }
        std::free(ci);
      }
    }
  }
  std::free(res);

  if (best_hz >= 55.0) {
    return static_cast<uint32_t>(std::clamp<long>(std::lround(best_hz), 60L, 165L));
  }
  return 60u;
#else
  (void)conn;
  (void)screen;
  return 60u;
#endif
}

}  // namespace

struct XcbDisplayState {
  OtohaUI* parent = nullptr;
  std::string name;
  xcb_connection_t* conn = nullptr;
  xcb_screen_t* screen = nullptr;
  float scale_factor = 1.0f;
  int32_t root_w = 0;
  int32_t root_h = 0;
  uint32_t refresh_hz = 60u;
  uint64_t frame_interval_us = 16667ULL;
  uint64_t last_metrics_refresh_ms = 0;
  xcb_visualid_t visual = XCB_NONE;
  xcb_colormap_t colormap = XCB_NONE;
  xcb_window_t window = XCB_NONE;
  xcb_gcontext_t gc = XCB_NONE;
  xcb_pixmap_t pixmap = XCB_NONE;
  uint32_t pix_w = 0;
  uint32_t pix_h = 0;
  bool pixmap_fresh = true;
  uint32_t prev_drawn_w = 0;
  uint32_t prev_drawn_h = 0;
  bool mapped = false;
  int32_t last_win_x = INT_MIN;
  int32_t last_win_y = INT_MIN;
  uint32_t win_w = 0;
  uint32_t win_h = 0;
  int32_t last_cursor_x = 120;
  int32_t last_cursor_y = 120;
  int32_t last_cursor_h = 20;
  std::vector<uint8_t> pixel_buf;
  std::unique_ptr<fcitx::HandlerTableEntryBase> event_filter;
  std::unique_ptr<fcitx::EventSourceTime> frame_timer;

  bool isReady() const { return conn != nullptr && screen != nullptr && window != XCB_NONE; }

  void refreshDisplayMetrics(bool force);
  void initWindow(fcitx::AddonInstance* xcb_addon);
  void ensurePixmap(uint32_t w, uint32_t h);
  void blitPixmap(uint32_t w, uint32_t h);
  void hide();
  void renderFrame(bool force_raise, bool freeze_pos);
  void scheduleFrame(bool freeze_pos);
  void destroy();
  ~XcbDisplayState() { destroy(); }
};

void XcbDisplayState::refreshDisplayMetrics(bool force) {
  if (!conn || !screen) return;
  const uint64_t now_ms = monotonicNowMs();
  // 会话打字期间（mapped==true）零 X11 往返；每次新起候选会话按 1.5s 节流刷新 DPI、根窗口尺寸与刷新率，
  // 解决 KDE/XWayland 登录竞态及动态调整屏幕缩放/刷新率后的适配问题。
  if (!force && (mapped || (last_metrics_refresh_ms > 0 && now_ms - last_metrics_refresh_ms < 1500ULL))) {
    return;
  }
  last_metrics_refresh_ms = now_ms;

  const float next_scale = queryXftScaleFactor(conn, screen);
  int32_t next_w = root_w;
  int32_t next_h = root_h;
  queryRootGeometry(conn, screen, next_w, next_h);
  const uint32_t next_hz = queryRefreshRateHz(conn, screen);

  const bool changed = std::fabs(next_scale - scale_factor) > 0.005f || next_w != root_w ||
                       next_h != root_h || next_hz != refresh_hz;
  scale_factor = next_scale;
  root_w = next_w;
  root_h = next_h;
  refresh_hz = next_hz;
  frame_interval_us = std::clamp<uint64_t>(1000000ULL / std::max(refresh_hz, 60u), 6000ULL, 16667ULL);
  if (!force && changed) {
    FCITX_INFO() << "otohaui: XCB display '" << name << "' metrics updated xft_scale="
                 << scale_factor << " root=" << root_w << "x" << root_h
                 << " refresh=" << refresh_hz << "Hz";
  }
}

void XcbDisplayState::initWindow(fcitx::AddonInstance* xcb_addon) {
  visual = findArgb32Visual(screen);
  if (visual == XCB_NONE) return;

  colormap = xcb_generate_id(conn);
  xcb_create_colormap(conn, XCB_COLORMAP_ALLOC_NONE, colormap, screen->root, visual);

  window = xcb_generate_id(conn);
  // 按 XCB_CW_* 枚举位递增顺序排列：BACK_PIXMAP=NONE 避免 XWayland 缩放/重绘前清屏闪烁
  const uint32_t mask = XCB_CW_BACK_PIXMAP | XCB_CW_BORDER_PIXEL | XCB_CW_BIT_GRAVITY |
                        XCB_CW_BACKING_STORE | XCB_CW_OVERRIDE_REDIRECT | XCB_CW_SAVE_UNDER |
                        XCB_CW_EVENT_MASK | XCB_CW_COLORMAP;
  const uint32_t values[8] = {
      XCB_BACK_PIXMAP_NONE,
      0u,
      XCB_GRAVITY_NORTH_WEST,
      XCB_BACKING_STORE_WHEN_MAPPED,
      1u,
      1u,
      XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_BUTTON_PRESS | XCB_EVENT_MASK_POINTER_MOTION |
          XCB_EVENT_MASK_LEAVE_WINDOW,
      colormap,
  };
  xcb_create_window(conn, 32, window, screen->root, -1000, -1000, 1, 1, 0,
                    XCB_WINDOW_CLASS_INPUT_OUTPUT, visual, mask, values);

  gc = xcb_generate_id(conn);
  const uint32_t gc_mask = XCB_GC_GRAPHICS_EXPOSURES;
  const uint32_t gc_vals[1] = {0u};
  xcb_create_gc(conn, gc, window, gc_mask, gc_vals);

  // 设置 WM_NAME 与 WM_CLASS，使 KWin XWayland 按 Fcitx 候选浮窗规则处理堆叠
  constexpr char kWmName[] = "Otoha Fluent Input Window";
  xcb_change_property(conn, XCB_PROP_MODE_REPLACE, window, XCB_ATOM_WM_NAME, XCB_ATOM_STRING, 8,
                      sizeof(kWmName) - 1, kWmName);
  constexpr char kWmClass[] = "fcitx\0fcitx";
  xcb_change_property(conn, XCB_PROP_MODE_REPLACE, window, XCB_ATOM_WM_CLASS, XCB_ATOM_STRING, 8,
                      sizeof(kWmClass) - 1, kWmClass);

  if (xcb_addon) {
    if (auto* ewmh = xcb_addon->call<fcitx::IXCBModule::ewmh>(name)) {
      // 与 Fcitx5 XCBInputWindow 对齐：使用 _NET_WM_WINDOW_TYPE_COMBO + PID
      if (ewmh->_NET_WM_WINDOW_TYPE_COMBO && ewmh->_NET_WM_WINDOW_TYPE) {
        xcb_ewmh_set_wm_window_type(ewmh, window, 1, &ewmh->_NET_WM_WINDOW_TYPE_COMBO);
      }
      if (ewmh->_NET_WM_PID) {
        xcb_ewmh_set_wm_pid(ewmh, window, static_cast<uint32_t>(::getpid()));
      }
      xcb_atom_t states[3] = {
          ewmh->_NET_WM_STATE_ABOVE,
          ewmh->_NET_WM_STATE_SKIP_TASKBAR,
          ewmh->_NET_WM_STATE_SKIP_PAGER,
      };
      xcb_ewmh_set_wm_state(ewmh, window, 3, states);
    }

    const xcb_atom_t xembed_info =
        xcb_addon->call<fcitx::IXCBModule::atom>(name, "_XEMBED_INFO", false);
    if (xembed_info != XCB_NONE) {
      const uint32_t xembed_data[2] = {0u, 1u};
      xcb_change_property(conn, XCB_PROP_MODE_REPLACE, window, xembed_info, xembed_info, 32, 2,
                          xembed_data);
    }

    event_filter = xcb_addon->call<fcitx::IXCBModule::addEventFilter>(
        name, [this](xcb_connection_t*, xcb_generic_event_t* ev) -> bool {
          if (!ev || !mapped) return false;
          const uint8_t type = ev->response_type & ~0x80u;
          if (type == XCB_BUTTON_PRESS) {
            auto* bp = reinterpret_cast<xcb_button_press_event_t*>(ev);
            if (bp->event != window) return false;
            const float inv_s = 1.0f / std::max(scale_factor, 0.75f);
            const float lx = static_cast<float>(bp->event_x) * inv_s;
            const float ly = static_cast<float>(bp->event_y) * inv_s;
            if (bp->detail == 1 && parent) {
              const bool shift_held = (bp->state & XCB_MOD_MASK_SHIFT) != 0;
              parent->handlePointerClick(lx, ly, shift_held);
            } else if (bp->detail == 4 && parent) {
              parent->handlePointerWheel(lx, ly, false);
            } else if (bp->detail == 5 && parent) {
              parent->handlePointerWheel(lx, ly, true);
            }
            return true;
          }
          if (type == XCB_MOTION_NOTIFY) {
            auto* mp = reinterpret_cast<xcb_motion_notify_event_t*>(ev);
            if (mp->event != window) return false;
            if (parent) {
              const float inv_s = 1.0f / std::max(scale_factor, 0.75f);
              if (parent->handlePointerMotion(static_cast<float>(mp->event_x) * inv_s,
                                              static_cast<float>(mp->event_y) * inv_s)) {
                renderFrame(false, false);
              }
            }
            return true;
          }
          if (type == XCB_LEAVE_NOTIFY) {
            auto* lp = reinterpret_cast<xcb_leave_notify_event_t*>(ev);
            if (lp->event != window) return false;
            if (parent && parent->handlePointerLeave()) {
              renderFrame(false, false);
            }
            return true;
          }
          if (type == XCB_EXPOSE) {
            auto* ex = reinterpret_cast<xcb_expose_event_t*>(ev);
            if (ex->window == window) {
              if (pixmap != XCB_NONE && pix_w > 0 && pix_h > 0) {
                blitPixmap(pix_w, pix_h);
                xcb_flush(conn);
              } else {
                renderFrame(false, false);
              }
              return true;
            }
          }
          return false;
        });
  }
  xcb_flush(conn);
}

void XcbDisplayState::ensurePixmap(uint32_t w, uint32_t h) {
  if (pixmap != XCB_NONE && pix_w == w && pix_h == h) return;
  if (pixmap != XCB_NONE) {
    xcb_free_pixmap(conn, pixmap);
    pixmap = XCB_NONE;
  }
  pixmap = xcb_generate_id(conn);
  xcb_create_pixmap(conn, 32, pixmap, window, static_cast<uint16_t>(w), static_cast<uint16_t>(h));
  pix_w = w;
  pix_h = h;
  pixmap_fresh = true;
  prev_drawn_w = 0;
  prev_drawn_h = 0;
}

void XcbDisplayState::blitPixmap(uint32_t w, uint32_t h) {
  if (pixmap == XCB_NONE || pix_w == 0 || pix_h == 0) return;
  const uint32_t copy_w = std::min(w, pix_w);
  const uint32_t copy_h = std::min(h, pix_h);
  if (copy_w == 0 || copy_h == 0) return;
  xcb_copy_area(conn, pixmap, window, gc, 0, 0, 0, 0, static_cast<uint16_t>(copy_w),
                static_cast<uint16_t>(copy_h));
}

void XcbDisplayState::hide() {
  frame_timer.reset();
  if (parent) {
    parent->onBackendHidden();
  }
  if (mapped && conn && window != XCB_NONE) {
    xcb_unmap_window(conn, window);
    xcb_flush(conn);
  }
  mapped = false;
  win_w = 0;
  win_h = 0;
  prev_drawn_w = 0;
  prev_drawn_h = 0;
  pixmap_fresh = true;
  last_win_x = INT_MIN;
  last_win_y = INT_MIN;
}

void XcbDisplayState::scheduleFrame(bool freeze_pos) {
  if (!parent || !parent->instance() || frame_timer) return;
  uint64_t interval_us = std::clamp<uint64_t>(frame_interval_us, 6000ULL, 16667ULL);
  if (parent->effectiveMotionTier() == OTOHA_UI_MOTION_TIER_LITE) {
    interval_us = std::max<uint64_t>(interval_us, 16667ULL);
  }
  const uint64_t accuracy_us = std::min<uint64_t>(1000ULL, interval_us / 6ULL);
  frame_timer = parent->instance()->eventLoop().addTimeEvent(
      CLOCK_MONOTONIC, fcitx::now(CLOCK_MONOTONIC) + interval_us, accuracy_us,
      [this, freeze_pos](fcitx::EventSourceTime*, uint64_t) {
        frame_timer.reset();
        if (mapped) renderFrame(false, freeze_pos);
        return true;
      });
}

void XcbDisplayState::renderFrame(bool force_raise, bool freeze_pos) {
  if (!isReady() || !parent || !parent->renderer()) return;
  const uint64_t now_ms = monotonicNowMs();
  const OtohaUiFrameMetrics m = parent->measureCurrent(now_ms);
  if (m.visible == 0 || m.buffer_w == 0 || m.buffer_h == 0) {
    hide();
    return;
  }

  const uint32_t w = m.buffer_w;
  const uint32_t h = m.buffer_h;
  const float eff_scale = std::clamp(scale_factor, 0.75f, 4.0f);
  const int32_t scr_w = root_w > 0 ? root_w : static_cast<int32_t>(screen->width_in_pixels);
  const int32_t scr_h = root_h > 0 ? root_h : static_cast<int32_t>(screen->height_in_pixels);
  const int32_t anchor_x = static_cast<int32_t>(std::lround(m.anchor_offset_x * eff_scale));
  const int32_t anchor_y = static_cast<int32_t>(std::lround(m.anchor_offset_y * eff_scale));
  const int32_t gap = static_cast<int32_t>(std::lround(4.0f * eff_scale));
  const int32_t min_cursor_h = static_cast<int32_t>(std::lround(16.0f * eff_scale));

  int32_t x = last_win_x;
  int32_t y = last_win_y;
  if (!freeze_pos || !mapped || x == INT_MIN || y == INT_MIN) {
    x = last_cursor_x - anchor_x;
    y = last_cursor_y + std::max(last_cursor_h, min_cursor_h) + gap - anchor_y;
    if (x + static_cast<int32_t>(w) > scr_w) {
      x = std::max(0, scr_w - static_cast<int32_t>(w));
    }
    if (x < 0) x = 0;
    if (y + static_cast<int32_t>(h) > scr_h) {
      y = std::max(0, last_cursor_y - static_cast<int32_t>(h) + anchor_y - gap);
    }
  }

  // 高水位分桶窗口尺寸（透明 ARGB 区域完全不可见，输入会话期间只增不缩），
  // 彻底避免 XWayland 因每次按键/收缩动画调用 configure_window(W|H) 重建后备缓冲导致闪烁。
  auto roundBucket = [](uint32_t v, uint32_t min_v, uint32_t step) -> uint32_t {
    const uint32_t base = std::max(v, min_v);
    return ((base + step - 1u) / step) * step;
  };
  const uint32_t max_avail_w = static_cast<uint32_t>(std::max(1, scr_w - x));
  const uint32_t max_avail_h = static_cast<uint32_t>(std::max(1, scr_h - y));
  const uint32_t min_bw = static_cast<uint32_t>(std::ceil(512.0f * eff_scale));
  const uint32_t min_bh = static_cast<uint32_t>(std::ceil(96.0f * eff_scale));
  uint32_t alloc_w = std::max(w, std::min(roundBucket(w, min_bw, 128u), max_avail_w));
  uint32_t alloc_h = std::max(h, std::min(roundBucket(h, min_bh, 64u), max_avail_h));
  if (mapped) {
    alloc_w = std::max(alloc_w, win_w);
    alloc_h = std::max(alloc_h, win_h);
  }

  ensurePixmap(alloc_w, alloc_h);
  // 首次或高水位扩容后整图清零上传保证空白区全透明；稳态动画帧仅清零并上传 max(curr, prev) 脏区，
  // 在杜绝收缩残影的同时大幅降低高分屏 XWayland 像素传输开销。
  const bool full_clear = pixmap_fresh || !mapped;
  const uint32_t dirty_w = full_clear ? alloc_w : std::min(alloc_w, std::max(w, prev_drawn_w));
  const uint32_t dirty_h = full_clear ? alloc_h : std::min(alloc_h, std::max(h, prev_drawn_h));
  const uint32_t dirty_stride = dirty_w * 4u;
  pixel_buf.resize(static_cast<size_t>(dirty_stride) * dirty_h);
  std::memset(pixel_buf.data(), 0, pixel_buf.size());
  const bool needs_more =
      parent->renderCurrentBgra(now_ms, pixel_buf.data(), w, h, dirty_stride);

  const uint32_t max_rows = std::max(1u, 65536u / std::max(dirty_stride, 1u));
  for (uint32_t row = 0; row < dirty_h; row += max_rows) {
    const uint32_t chunk_h = std::min(max_rows, dirty_h - row);
    xcb_put_image(conn, XCB_IMAGE_FORMAT_Z_PIXMAP, pixmap, gc, static_cast<uint16_t>(dirty_w),
                  static_cast<uint16_t>(chunk_h), 0, static_cast<int16_t>(row), 0, 32,
                  chunk_h * dirty_stride,
                  pixel_buf.data() + static_cast<size_t>(row) * dirty_stride);
  }
  pixmap_fresh = false;
  prev_drawn_w = w;
  prev_drawn_h = h;

  // 仅在首次映射、坐标变化、高水位扩容或显式置顶时发 configure_window
  uint16_t cfg_mask = 0;
  uint32_t cfg_vals[5];
  size_t cfg_n = 0;
  const bool was_mapped = mapped;
  if (!mapped || x != last_win_x || y != last_win_y) {
    cfg_mask |= XCB_CONFIG_WINDOW_X | XCB_CONFIG_WINDOW_Y;
    cfg_vals[cfg_n++] = static_cast<uint32_t>(x);
    cfg_vals[cfg_n++] = static_cast<uint32_t>(y);
    last_win_x = x;
    last_win_y = y;
  }
  if (!mapped || alloc_w != win_w || alloc_h != win_h) {
    cfg_mask |= XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT;
    cfg_vals[cfg_n++] = alloc_w;
    cfg_vals[cfg_n++] = alloc_h;
    win_w = alloc_w;
    win_h = alloc_h;
  }
  if (!mapped || force_raise) {
    cfg_mask |= XCB_CONFIG_WINDOW_STACK_MODE;
    cfg_vals[cfg_n++] = XCB_STACK_MODE_ABOVE;
  }
  if (cfg_mask != 0) {
    xcb_configure_window(conn, window, cfg_mask, cfg_vals);
  }

  if (!mapped) {
    xcb_map_window(conn, window);
    mapped = true;
  }

  blitPixmap(was_mapped ? dirty_w : alloc_w, was_mapped ? dirty_h : alloc_h);
  xcb_flush(conn);

  if (needs_more) {
    scheduleFrame(freeze_pos);
  }
}

void XcbDisplayState::destroy() {
  frame_timer.reset();
  event_filter.reset();
  if (conn) {
    if (pixmap != XCB_NONE) {
      xcb_free_pixmap(conn, pixmap);
      pixmap = XCB_NONE;
      pix_w = 0;
      pix_h = 0;
    }
    if (gc != XCB_NONE) {
      xcb_free_gc(conn, gc);
      gc = XCB_NONE;
    }
    if (window != XCB_NONE) {
      xcb_destroy_window(conn, window);
      window = XCB_NONE;
    }
    if (colormap != XCB_NONE) {
      xcb_free_colormap(conn, colormap);
      colormap = XCB_NONE;
    }
    xcb_flush(conn);
  }
  mapped = false;
  pixmap_fresh = true;
  prev_drawn_w = 0;
  prev_drawn_h = 0;
  last_win_x = INT_MIN;
  last_win_y = INT_MIN;
  win_w = 0;
  win_h = 0;
}

XcbBackend::XcbBackend(OtohaUI* parent) : parent_(parent) {
  // 构造函数内禁止传 forceLoad=true（Fcitx5 loadAddons 不可重入）；xcb 已通过 OptionalDependencies 预先加载
  auto* xcb_addon = parent_->instance()->addonManager().addon("xcb", false);
  if (!xcb_addon) return;

  created_cb_ = xcb_addon->call<fcitx::IXCBModule::addConnectionCreatedCallback>(
      [this](const std::string& name, xcb_connection_t* conn, int screen, fcitx::FocusGroup*) {
        onDisplayAdded(name, conn, screen);
      });
  closed_cb_ = xcb_addon->call<fcitx::IXCBModule::addConnectionClosedCallback>(
      [this](const std::string& name, xcb_connection_t*) { onDisplayRemoved(name); });
}

XcbBackend::~XcbBackend() {
  hideAll();
  displays_.clear();
}

void XcbBackend::onDisplayAdded(const std::string& name, xcb_connection_t* conn, int screen_num) {
  if (!conn) return;
  auto* scr = screenAt(conn, screen_num);
  if (!scr) return;
  auto st = std::make_unique<XcbDisplayState>();
  st->parent = parent_;
  st->name = name;
  st->conn = conn;
  st->screen = scr;
  st->refreshDisplayMetrics(/*force=*/true);
  auto* xcb_addon = parent_->instance()->addonManager().addon("xcb", false);
  st->initWindow(xcb_addon);
  const bool ok = st->isReady();
  FCITX_INFO() << "otohaui: XCB display '" << name
               << "' argb32=" << (ok ? "available" : "unavailable")
               << " xft_scale=" << st->scale_factor
               << " root=" << st->root_w << "x" << st->root_h
               << " refresh=" << st->refresh_hz << "Hz";
  if (ok) {
    displays_[name] = std::move(st);
    if (parent_) parent_->notifyAvailabilityChanged();
  }
}

void XcbBackend::onDisplayRemoved(const std::string& name) {
  displays_.erase(name);
  if (parent_) parent_->notifyAvailabilityChanged();
}

XcbDisplayState* XcbBackend::resolveDisplay(const std::string& display) const {
  std::string key = display;
  if (key.rfind("x11:", 0) == 0) {
    key = key.substr(4);
  }
  auto it = displays_.find(key);
  if (it != displays_.end()) return it->second.get();
  if (!displays_.empty()) return displays_.begin()->second.get();
  return nullptr;
}

bool XcbBackend::hasAnySupport() const { return !displays_.empty(); }

bool XcbBackend::supportsDisplay(const std::string& display) const {
  if (display.rfind("x11:", 0) != 0) return false;
  return resolveDisplay(display) != nullptr;
}

float XcbBackend::scaleFactorForDisplay(const std::string& display) const {
  if (auto* st = resolveDisplay(display)) {
    st->refreshDisplayMetrics(/*force=*/false);
    return st->scale_factor;
  }
  return 1.0f;
}

uint32_t XcbBackend::maxLogicalWidthForDisplay(const std::string& display) const {
  if (auto* st = resolveDisplay(display); st && st->screen) {
    st->refreshDisplayMetrics(/*force=*/false);
    const int32_t scr_w = st->root_w > 0 ? st->root_w : static_cast<int32_t>(st->screen->width_in_pixels);
    const float logical_scr =
        static_cast<float>(scr_w) / std::max(st->scale_factor, 0.75f);
    return static_cast<uint32_t>(std::clamp(logical_scr * 0.80f, 480.0f, 1200.0f));
  }
  return 920u;
}

void XcbBackend::present(const std::string& display, fcitx::InputContext* ic, bool visible,
                         bool freeze_pos) {
  auto* st = resolveDisplay(display);
  if (!st || !st->isReady()) return;
  if (!visible) {
    st->hide();
    return;
  }
  if (ic && !freeze_pos) {
    const auto rect = ic->cursorRect();
    if (rect.left() != 0 || rect.top() != 0 || rect.height() != 0) {
      st->last_cursor_x = rect.left();
      st->last_cursor_y = rect.top();
      st->last_cursor_h = rect.height();
    }
  }
  st->frame_timer.reset();
  st->renderFrame(/*force_raise=*/!freeze_pos, freeze_pos);
}

void XcbBackend::hideAll() {
  for (auto& [_, st] : displays_) {
    st->hide();
  }
}

}  // namespace otoha::fcitx5_ui

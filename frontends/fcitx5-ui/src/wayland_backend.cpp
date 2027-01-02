// Wayland zwp_input_panel_v1 + wp_fractional_scale_v1 + wp_viewporter + wl_shm 双缓冲渲染后端。
// SPDX-License-Identifier: GPL-3.0-or-later
// Wayland input panel surface hide/destroy 生命周期与 wl_buffer.release 延迟重绘模式参考自
// Fcitx5 classicui (Copyright (C) 2017 CSSlayer <wengxt@gmail.com>, LGPL-2.1-or-later)。
#include "wayland_backend.h"
#include "otoha_ui.h"

#include "fractional-scale-v1-client-protocol.h"
#include "input-method-unstable-v1-client-protocol.h"
#include "viewporter-client-protocol.h"

#include <wayland_public.h>
#include <fcitx-utils/event.h>
#include <fcitx-utils/log.h>
#include <linux/input-event-codes.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <wayland-client.h>

#include <algorithm>
#include <cmath>
#include <cstring>

namespace otoha::fcitx5_ui {

namespace {

int createAnonymousShmFd(size_t size) {
  int fd = static_cast<int>(::syscall(SYS_memfd_create, "otoha-ui-shm", MFD_CLOEXEC));
  if (fd < 0) return -1;
  if (::ftruncate(fd, static_cast<off_t>(size)) < 0) {
    ::close(fd);
    return -1;
  }
  return fd;
}

struct ShmBufferSlot {
  otoha::fcitx5_ui::WaylandDisplayState* owner = nullptr;
  wl_buffer* buffer = nullptr;
  uint8_t* data = nullptr;
  size_t size_bytes = 0;
  uint32_t width = 0;
  uint32_t height = 0;
  uint32_t stride = 0;
  bool busy = false;

  void destroy() {
    if (buffer) {
      wl_buffer_destroy(buffer);
      buffer = nullptr;
    }
    if (data && size_bytes > 0) {
      ::munmap(data, size_bytes);
      data = nullptr;
    }
    size_bytes = 0;
    width = 0;
    height = 0;
    stride = 0;
    busy = false;
  }

  ~ShmBufferSlot() { destroy(); }
};

}  // namespace

struct WaylandDisplayState {
  OtohaUI* parent = nullptr;
  std::string name;
  wl_display* display = nullptr;
  wl_registry* registry = nullptr;
  wl_compositor* compositor = nullptr;
  wl_shm* shm = nullptr;
  zwp_input_panel_v1* input_panel = nullptr;
  wp_viewporter* viewporter = nullptr;
  wp_fractional_scale_manager_v1* fractional_mgr = nullptr;
  wl_seat* seat = nullptr;
  wl_pointer* pointer = nullptr;
  wl_keyboard* keyboard = nullptr;

  wl_surface* surface = nullptr;
  zwp_input_panel_surface_v1* panel_surface = nullptr;
  wp_viewport* viewport = nullptr;
  wp_fractional_scale_v1* fractional_scale = nullptr;
  wl_callback* frame_cb = nullptr;
  std::unique_ptr<fcitx::EventSource> defer_redraw;

  ShmBufferSlot slots[2];
  float scale_factor = 1.0f;
  uint32_t alloc_logical_w = 0;
  uint32_t alloc_logical_h = 0;
  uint64_t last_render_ms = 0;
  bool mapped = false;
  bool pending_redraw = false;
  bool pointer_inside = false;
  bool shift_held = false;
  double pointer_x = 0.0;
  double pointer_y = 0.0;

  double axis_accum = 0.0;
  int32_t axis_value120_accum = 0;
  bool frame_has_axis = false;
  bool frame_has_discrete = false;
  bool frame_has_v120 = false;
  double frame_axis = 0.0;
  int32_t frame_discrete = 0;
  int32_t frame_v120 = 0;

  void resetAxisFrame() {
    frame_has_axis = false;
    frame_has_discrete = false;
    frame_has_v120 = false;
    frame_axis = 0.0;
    frame_discrete = 0;
    frame_v120 = 0;
  }
  void resetAxisState() {
    axis_accum = 0.0;
    axis_value120_accum = 0;
    resetAxisFrame();
  }

  bool hasOverlaySupport() const {
    return compositor != nullptr && shm != nullptr && input_panel != nullptr;
  }

  void ensureSurface();
  void cancelFrameCallback();
  void scheduleDeferRedraw();
  void hide();
  void renderAndCommit();
  void scheduleNextFrame();
  void destroySurface();
  void destroyAll();
  ~WaylandDisplayState() { destroyAll(); }
};

namespace {

static const wl_buffer_listener kBufferListener = {
    .release = [](void* data, wl_buffer*) {
      auto* slot = static_cast<ShmBufferSlot*>(data);
      slot->busy = false;
      if (slot->owner && slot->owner->pending_redraw && slot->owner->mapped) {
        slot->owner->scheduleDeferRedraw();
      }
    },
};

static const wp_fractional_scale_v1_listener kFractionalScaleListener = {
    .preferred_scale = [](void* data, wp_fractional_scale_v1*, uint32_t scale120) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (scale120 > 0) {
        st->scale_factor = std::clamp(static_cast<float>(scale120) / 120.0f, 0.75f, 4.0f);
        if (st->parent) {
          st->parent->applyRendererConfig(st->scale_factor);
        }
        if (st->mapped) {
          st->renderAndCommit();
        }
      }
    },
};

static const wl_callback_listener kFrameListener = {
    .done = [](void* data, wl_callback* cb, uint32_t) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (st->frame_cb == cb) {
        wl_callback_destroy(cb);
        st->frame_cb = nullptr;
      }
      if (!st->mapped) return;
      if (st->parent && st->parent->effectiveMotionTier() == OTOHA_UI_MOTION_TIER_LITE &&
          st->last_render_ms > 0) {
        const uint64_t now_ms = monotonicNowMs();
        if (now_ms >= st->last_render_ms && now_ms - st->last_render_ms < 14ULL) {
          if (st->surface) {
            st->scheduleNextFrame();
            wl_surface_commit(st->surface);
            if (st->display) wl_display_flush(st->display);
          }
          return;
        }
      }
      st->renderAndCommit();
    },
};

static const wl_pointer_listener kPointerListener = {
    .enter = [](void* data, wl_pointer*, uint32_t, wl_surface* surf, wl_fixed_t sx, wl_fixed_t sy) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      st->pointer_inside = (surf != nullptr && surf == st->surface);
      st->pointer_x = wl_fixed_to_double(sx);
      st->pointer_y = wl_fixed_to_double(sy);
      if (st->pointer_inside && st->mapped && st->parent) {
        if (st->parent->handlePointerMotion(static_cast<float>(st->pointer_x),
                                            static_cast<float>(st->pointer_y))) {
          st->renderAndCommit();
        }
      }
    },
    .leave = [](void* data, wl_pointer*, uint32_t, wl_surface*) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      st->pointer_inside = false;
      st->resetAxisState();
      if (st->mapped && st->parent) {
        if (st->parent->handlePointerLeave()) {
          st->renderAndCommit();
        }
      }
    },
    .motion = [](void* data, wl_pointer*, uint32_t, wl_fixed_t sx, wl_fixed_t sy) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      st->pointer_x = wl_fixed_to_double(sx);
      st->pointer_y = wl_fixed_to_double(sy);
      if (st->pointer_inside && st->mapped && st->parent) {
        if (st->parent->handlePointerMotion(static_cast<float>(st->pointer_x),
                                            static_cast<float>(st->pointer_y))) {
          st->renderAndCommit();
        }
      }
    },
    .button = [](void* data, wl_pointer*, uint32_t, uint32_t, uint32_t button, uint32_t state) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (!st->pointer_inside || !st->mapped || state != WL_POINTER_BUTTON_STATE_PRESSED) return;
      if (button == BTN_LEFT && st->parent) {
        st->parent->handlePointerClick(static_cast<float>(st->pointer_x),
                                       static_cast<float>(st->pointer_y), st->shift_held);
      }
    },
    .axis = [](void* data, wl_pointer* ptr, uint32_t, uint32_t axis, wl_fixed_t value) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (!st->pointer_inside || !st->mapped || axis != WL_POINTER_AXIS_VERTICAL_SCROLL) return;
      const double v = wl_fixed_to_double(value);
      if (wl_pointer_get_version(ptr) >= 5u) {
        st->frame_has_axis = true;
        st->frame_axis += v;
        return;
      }
      st->axis_accum += v;
      while (st->axis_accum >= 15.0 && st->parent) {
        st->axis_accum -= 15.0;
        st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                       static_cast<float>(st->pointer_y), true);
      }
      while (st->axis_accum <= -15.0 && st->parent) {
        st->axis_accum += 15.0;
        st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                       static_cast<float>(st->pointer_y), false);
      }
    },
    .frame = [](void* data, wl_pointer*) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (st->pointer_inside && st->mapped && st->parent) {
        if (st->frame_has_v120) {
          st->axis_value120_accum += st->frame_v120;
          st->axis_accum = 0.0;
          while (st->axis_value120_accum >= 120) {
            st->axis_value120_accum -= 120;
            st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                           static_cast<float>(st->pointer_y), true);
          }
          while (st->axis_value120_accum <= -120) {
            st->axis_value120_accum += 120;
            st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                           static_cast<float>(st->pointer_y), false);
          }
        } else if (st->frame_has_discrete && st->frame_discrete != 0) {
          st->axis_accum = 0.0;
          st->axis_value120_accum = 0;
          const bool down = (st->frame_discrete > 0);
          const int32_t steps = std::min(std::abs(st->frame_discrete), 16);
          for (int32_t i = 0; i < steps; ++i) {
            st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                           static_cast<float>(st->pointer_y), down);
          }
        } else if (st->frame_has_axis) {
          st->axis_accum += st->frame_axis;
          while (st->axis_accum >= 15.0) {
            st->axis_accum -= 15.0;
            st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                           static_cast<float>(st->pointer_y), true);
          }
          while (st->axis_accum <= -15.0) {
            st->axis_accum += 15.0;
            st->parent->handlePointerWheel(static_cast<float>(st->pointer_x),
                                           static_cast<float>(st->pointer_y), false);
          }
        }
      }
      st->resetAxisFrame();
    },
    .axis_source = [](void*, wl_pointer*, uint32_t) {},
    .axis_stop = [](void* data, wl_pointer*, uint32_t, uint32_t axis) {
      if (axis == WL_POINTER_AXIS_VERTICAL_SCROLL) {
        static_cast<WaylandDisplayState*>(data)->resetAxisState();
      }
    },
    .axis_discrete = [](void* data, wl_pointer*, uint32_t axis, int32_t discrete) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (axis == WL_POINTER_AXIS_VERTICAL_SCROLL) {
        st->frame_has_discrete = true;
        st->frame_discrete += discrete;
      }
    },
#ifdef WL_POINTER_AXIS_VALUE120_SINCE_VERSION
    .axis_value120 = [](void* data, wl_pointer*, uint32_t axis, int32_t value120) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (axis == WL_POINTER_AXIS_VERTICAL_SCROLL) {
        st->frame_has_v120 = true;
        st->frame_v120 += value120;
      }
    },
#endif
#ifdef WL_POINTER_AXIS_RELATIVE_DIRECTION_SINCE_VERSION
    .axis_relative_direction = [](void*, wl_pointer*, uint32_t, uint32_t) {},
#endif
};

static const wl_keyboard_listener kKeyboardListener = {
    .keymap = [](void*, wl_keyboard*, uint32_t, int32_t fd, uint32_t) {
      if (fd >= 0) ::close(fd);
    },
    .enter = [](void*, wl_keyboard*, uint32_t, wl_surface*, wl_array*) {},
    .leave = [](void* data, wl_keyboard*, uint32_t, wl_surface*) {
      static_cast<WaylandDisplayState*>(data)->shift_held = false;
    },
    .key = [](void*, wl_keyboard*, uint32_t, uint32_t, uint32_t, uint32_t) {},
    .modifiers = [](void* data, wl_keyboard*, uint32_t, uint32_t mods_depressed,
                    uint32_t mods_latched, uint32_t, uint32_t) {
      // 标准 XKB 键位映射中 bit 0 为 Shift（与 XCB_MOD_MASK_SHIFT 一致）。
      static_cast<WaylandDisplayState*>(data)->shift_held =
          ((mods_depressed | mods_latched) & 1u) != 0;
    },
    .repeat_info = [](void*, wl_keyboard*, int32_t, int32_t) {},
};

static const wl_seat_listener kSeatListener = {
    .capabilities = [](void* data, wl_seat* seat, uint32_t caps) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      const bool has_ptr = (caps & WL_SEAT_CAPABILITY_POINTER) != 0;
      if (has_ptr && !st->pointer) {
        st->pointer = wl_seat_get_pointer(seat);
        if (st->pointer) {
          wl_pointer_add_listener(st->pointer, &kPointerListener, st);
        }
      } else if (!has_ptr && st->pointer) {
        wl_pointer_destroy(st->pointer);
        st->pointer = nullptr;
        st->resetAxisState();
      }
      const bool has_kbd = (caps & WL_SEAT_CAPABILITY_KEYBOARD) != 0;
      if (has_kbd && !st->keyboard) {
        st->keyboard = wl_seat_get_keyboard(seat);
        if (st->keyboard) {
          wl_keyboard_add_listener(st->keyboard, &kKeyboardListener, st);
        }
      } else if (!has_kbd && st->keyboard) {
        wl_keyboard_destroy(st->keyboard);
        st->keyboard = nullptr;
        st->shift_held = false;
      }
    },
    .name = [](void*, wl_seat*, const char*) {},
};

static const wl_registry_listener kRegistryListener = {
    .global = [](void* data, wl_registry* reg, uint32_t name, const char* iface, uint32_t ver) {
      auto* st = static_cast<WaylandDisplayState*>(data);
      if (std::strcmp(iface, wl_compositor_interface.name) == 0 && !st->compositor) {
        st->compositor = static_cast<wl_compositor*>(
            wl_registry_bind(reg, name, &wl_compositor_interface, std::min(ver, 4u)));
      } else if (std::strcmp(iface, wl_shm_interface.name) == 0 && !st->shm) {
        st->shm = static_cast<wl_shm*>(wl_registry_bind(reg, name, &wl_shm_interface, 1u));
      } else if (std::strcmp(iface, zwp_input_panel_v1_interface.name) == 0 && !st->input_panel) {
        st->input_panel = static_cast<zwp_input_panel_v1*>(
            wl_registry_bind(reg, name, &zwp_input_panel_v1_interface, 1u));
      } else if (std::strcmp(iface, wp_viewporter_interface.name) == 0 && !st->viewporter) {
        st->viewporter = static_cast<wp_viewporter*>(
            wl_registry_bind(reg, name, &wp_viewporter_interface, 1u));
      } else if (std::strcmp(iface, wp_fractional_scale_manager_v1_interface.name) == 0 &&
                 !st->fractional_mgr) {
        st->fractional_mgr = static_cast<wp_fractional_scale_manager_v1*>(
            wl_registry_bind(reg, name, &wp_fractional_scale_manager_v1_interface, 1u));
      } else if (std::strcmp(iface, wl_seat_interface.name) == 0 && !st->seat) {
#ifdef WL_POINTER_AXIS_VALUE120_SINCE_VERSION
        const uint32_t max_seat_ver = 8u;
#else
        const uint32_t max_seat_ver = 5u;
#endif
        st->seat = static_cast<wl_seat*>(
            wl_registry_bind(reg, name, &wl_seat_interface, std::min(ver, max_seat_ver)));
        if (st->seat) {
          wl_seat_add_listener(st->seat, &kSeatListener, st);
        }
      }
    },
    .global_remove = [](void*, wl_registry*, uint32_t) {},
};

}  // namespace

void WaylandDisplayState::ensureSurface() {
  if (surface || !hasOverlaySupport()) return;
  surface = wl_compositor_create_surface(compositor);
  if (!surface) return;

  panel_surface = zwp_input_panel_v1_get_input_panel_surface(input_panel, surface);
  if (panel_surface) {
    zwp_input_panel_surface_v1_set_overlay_panel(panel_surface);
  }
  if (viewporter) {
    viewport = wp_viewporter_get_viewport(viewporter, surface);
  }
  if (fractional_mgr) {
    fractional_scale =
        wp_fractional_scale_manager_v1_get_fractional_scale(fractional_mgr, surface);
    if (fractional_scale) {
      wp_fractional_scale_v1_add_listener(fractional_scale, &kFractionalScaleListener, this);
    }
  }
}

void WaylandDisplayState::cancelFrameCallback() {
  if (frame_cb) {
    wl_callback_destroy(frame_cb);
    frame_cb = nullptr;
  }
}

void WaylandDisplayState::scheduleDeferRedraw() {
  if (defer_redraw || !parent || !parent->instance()) return;
  defer_redraw = parent->instance()->eventLoop().addDeferEvent([this](fcitx::EventSource*) {
    defer_redraw.reset();
    if (pending_redraw && mapped) {
      pending_redraw = false;
      renderAndCommit();
    }
    return true;
  });
}

void WaylandDisplayState::hide() {
  cancelFrameCallback();
  pending_redraw = false;
  last_render_ms = 0;
  defer_redraw.reset();
  if (parent) {
    parent->onBackendHidden();
  }
  if (mapped && surface) {
    wl_surface_attach(surface, nullptr, 0, 0);
    wl_surface_commit(surface);
  }
  // 与上游 Fcitx5 classicui 一致：隐藏与挂起时彻底销毁 panel_surface 与 wl_surface，
  // 避免 KWin InputMethod::setPanel() 切换 UI 后残留已被合成器销毁的旧 InputPanelV1Window。
  destroySurface();
  if (display) wl_display_flush(display);
  pointer_inside = false;
  resetAxisState();
}

void WaylandDisplayState::scheduleNextFrame() {
  if (frame_cb || !surface) return;
  frame_cb = wl_surface_frame(surface);
  if (frame_cb) {
    wl_callback_add_listener(frame_cb, &kFrameListener, this);
  }
}

void WaylandDisplayState::renderAndCommit() {
  if (!hasOverlaySupport() || !parent || !parent->renderer()) return;
  ensureSurface();
  if (!surface || !panel_surface) return;

  const uint64_t now_ms = monotonicNowMs();
  const OtohaUiFrameMetrics m = parent->measureCurrent(now_ms);
  if (m.visible == 0 || m.buffer_w == 0 || m.buffer_h == 0) {
    hide();
    return;
  }

  // 选择空闲的双缓冲槽位
  ShmBufferSlot* chosen = nullptr;
  for (auto& slot : slots) {
    if (!slot.busy) {
      chosen = &slot;
      break;
    }
  }
  if (!chosen) {
    // 合成器尚未释放任一缓冲，记录挂起标记并等待 buffer.release 延迟重绘或下一次 vsync
    pending_redraw = true;
    scheduleNextFrame();
    wl_surface_commit(surface);
    if (display) wl_display_flush(display);
    return;
  }
  pending_redraw = false;
  chosen->owner = this;

  // 会话内高水位分桶 SHM 尺寸（只增不缩，右侧/底侧保持全透明，隐藏时 destroySurface 重置），
  // 消除连续打字与面板收缩动画期间的逐帧 memfd/mmap 重建与 KWin 表面几何抖动。
  auto roundBucket = [](uint32_t v, uint32_t min_v, uint32_t step) -> uint32_t {
    const uint32_t base = std::max(v, min_v);
    return ((base + step - 1u) / step) * step;
  };
  uint32_t target_lw = roundBucket(m.logical_w, 256u, 64u);
  uint32_t target_lh = roundBucket(m.logical_h, 72u, 32u);
  if (mapped) {
    target_lw = std::max(target_lw, alloc_logical_w);
    target_lh = std::max(target_lh, alloc_logical_h);
  }
  alloc_logical_w = target_lw;
  alloc_logical_h = target_lh;

  uint32_t target_bw = 0;
  uint32_t target_bh = 0;
  if (viewport) {
    const float sc = std::clamp(scale_factor, 0.75f, 4.0f);
    target_bw = std::max(m.buffer_w, static_cast<uint32_t>(std::ceil(alloc_logical_w * sc)));
    target_bh = std::max(m.buffer_h, static_cast<uint32_t>(std::ceil(alloc_logical_h * sc)));
  } else {
    const uint32_t int_scale = static_cast<uint32_t>(std::max(1l, std::lround(scale_factor)));
    target_bw = std::max(m.buffer_w, alloc_logical_w * int_scale);
    target_bh = std::max(m.buffer_h, alloc_logical_h * int_scale);
  }

  const uint32_t stride = target_bw * 4u;
  const size_t need_bytes = static_cast<size_t>(stride) * target_bh;
  if (chosen->width != target_bw || chosen->height != target_bh || !chosen->buffer) {
    chosen->destroy();
    int fd = createAnonymousShmFd(need_bytes);
    if (fd < 0) return;
    void* mem = ::mmap(nullptr, need_bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (mem == MAP_FAILED) {
      ::close(fd);
      return;
    }
    wl_shm_pool* pool = wl_shm_create_pool(shm, fd, static_cast<int32_t>(need_bytes));
    ::close(fd);
    if (!pool) {
      ::munmap(mem, need_bytes);
      return;
    }
    wl_buffer* buf = wl_shm_pool_create_buffer(pool, 0, static_cast<int32_t>(target_bw),
                                               static_cast<int32_t>(target_bh),
                                               static_cast<int32_t>(stride),
                                               WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);
    if (!buf) {
      ::munmap(mem, need_bytes);
      return;
    }
    wl_buffer_add_listener(buf, &kBufferListener, chosen);
    chosen->buffer = buf;
    chosen->data = static_cast<uint8_t*>(mem);
    chosen->size_bytes = need_bytes;
    chosen->width = target_bw;
    chosen->height = target_bh;
    chosen->stride = stride;
  }

  std::memset(chosen->data, 0, chosen->size_bytes);
  const bool needs_more = parent->renderCurrentBgra(now_ms, chosen->data, m.buffer_w, m.buffer_h,
                                                    chosen->stride);

  if (viewport) {
    wl_surface_set_buffer_scale(surface, 1);
    wp_viewport_set_destination(viewport, static_cast<int32_t>(alloc_logical_w),
                                static_cast<int32_t>(alloc_logical_h));
  } else {
    const int32_t int_scale = std::max(1, static_cast<int32_t>(std::lround(scale_factor)));
    wl_surface_set_buffer_scale(surface, int_scale);
  }

  chosen->busy = true;
  mapped = true;
  wl_surface_attach(surface, chosen->buffer, 0, 0);
  wl_surface_damage_buffer(surface, 0, 0, static_cast<int32_t>(chosen->width),
                           static_cast<int32_t>(chosen->height));
  if (needs_more) {
    scheduleNextFrame();
  }
  wl_surface_commit(surface);
  if (display) wl_display_flush(display);
  last_render_ms = now_ms;
}

void WaylandDisplayState::destroySurface() {
  cancelFrameCallback();
  pending_redraw = false;
  last_render_ms = 0;
  defer_redraw.reset();
  for (auto& s : slots) {
    s.destroy();
    s.owner = nullptr;
  }
  if (fractional_scale) {
    wp_fractional_scale_v1_destroy(fractional_scale);
    fractional_scale = nullptr;
  }
  if (viewport) {
    wp_viewport_destroy(viewport);
    viewport = nullptr;
  }
  if (panel_surface) {
    zwp_input_panel_surface_v1_destroy(panel_surface);
    panel_surface = nullptr;
  }
  if (surface) {
    wl_surface_destroy(surface);
    surface = nullptr;
  }
  mapped = false;
  alloc_logical_w = 0;
  alloc_logical_h = 0;
}

void WaylandDisplayState::destroyAll() {
  destroySurface();
  if (keyboard) {
    wl_keyboard_destroy(keyboard);
    keyboard = nullptr;
  }
  shift_held = false;
  if (pointer) {
    wl_pointer_destroy(pointer);
    pointer = nullptr;
  }
  resetAxisState();
  if (seat) {
    wl_seat_destroy(seat);
    seat = nullptr;
  }
  if (fractional_mgr) {
    wp_fractional_scale_manager_v1_destroy(fractional_mgr);
    fractional_mgr = nullptr;
  }
  if (viewporter) {
    wp_viewporter_destroy(viewporter);
    viewporter = nullptr;
  }
  if (input_panel) {
    zwp_input_panel_v1_destroy(input_panel);
    input_panel = nullptr;
  }
  if (shm) {
    wl_shm_destroy(shm);
    shm = nullptr;
  }
  if (compositor) {
    wl_compositor_destroy(compositor);
    compositor = nullptr;
  }
  if (registry) {
    wl_registry_destroy(registry);
    registry = nullptr;
  }
}

WaylandBackend::WaylandBackend(OtohaUI* parent) : parent_(parent) {
  // 构造函数内禁止传 forceLoad=true（Fcitx5 loadAddons 不可重入）；wayland 已通过 OptionalDependencies 预先加载
  auto* wl_addon = parent_->instance()->addonManager().addon("wayland", false);
  if (!wl_addon) return;

  created_cb_ = wl_addon->call<fcitx::IWaylandModule::addConnectionCreatedCallback>(
      [this](const std::string& name, wl_display* display, fcitx::FocusGroup*) {
        onDisplayAdded(name, display);
      });
  closed_cb_ = wl_addon->call<fcitx::IWaylandModule::addConnectionClosedCallback>(
      [this](const std::string& name, wl_display*) { onDisplayRemoved(name); });
}

WaylandBackend::~WaylandBackend() {
  hideAll();
  displays_.clear();
}

void WaylandBackend::onDisplayAdded(const std::string& name, wl_display* display) {
  if (!display) return;
  auto st = std::make_unique<WaylandDisplayState>();
  st->parent = parent_;
  st->name = name;
  st->display = display;
  st->registry = wl_display_get_registry(display);
  if (st->registry) {
    wl_registry_add_listener(st->registry, &kRegistryListener, st.get());
    wl_display_roundtrip(display);
  }
  const bool ok = st->hasOverlaySupport();
  FCITX_INFO() << "otohaui: Wayland display '" << name
               << "' zwp_input_panel_v1=" << (ok ? "available" : "unavailable")
               << " viewporter=" << (st->viewporter != nullptr)
               << " fractional_scale=" << (st->fractional_mgr != nullptr);
  displays_[name] = std::move(st);
  if (parent_) {
    parent_->notifyAvailabilityChanged();
  }
}

void WaylandBackend::onDisplayRemoved(const std::string& name) {
  displays_.erase(name);
  if (parent_) {
    parent_->notifyAvailabilityChanged();
  }
}

WaylandDisplayState* WaylandBackend::resolveDisplay(const std::string& display) const {
  // Fcitx5 display 字符串形如 "wayland:" 或 "wayland:wayland-1"
  std::string key = display;
  if (key.rfind("wayland:", 0) == 0) {
    key = key.substr(8);
  }
  auto it = displays_.find(key);
  if (it != displays_.end()) return it->second.get();
  for (const auto& [_, st] : displays_) {
    if (st->hasOverlaySupport()) return st.get();
  }
  return nullptr;
}

bool WaylandBackend::hasAnyOverlaySupport() const {
  for (const auto& [_, st] : displays_) {
    if (st->hasOverlaySupport()) return true;
  }
  return false;
}

bool WaylandBackend::supportsDisplay(const std::string& display) const {
  if (display.rfind("wayland:", 0) != 0) return false;
  auto* st = resolveDisplay(display);
  return st != nullptr && st->hasOverlaySupport();
}

float WaylandBackend::scaleFactorForDisplay(const std::string& display) const {
  if (auto* st = resolveDisplay(display)) {
    return st->scale_factor;
  }
  return 1.0f;
}

void WaylandBackend::present(const std::string& display, bool visible) {
  auto* st = resolveDisplay(display);
  if (!st || !st->hasOverlaySupport()) return;
  if (!visible) {
    st->hide();
  } else {
    st->renderAndCommit();
  }
}

void WaylandBackend::hideAll() {
  for (auto& [_, st] : displays_) {
    st->hide();
  }
}

}  // namespace otoha::fcitx5_ui

/* Otoha Fcitx5 流畅候选框纯 Rust 动效与光栅化引擎 C99 ABI 头文件。
 *
 * 供 frontends/fcitx5-ui (C++20) 静态链接调用；零网络依赖、零异常跨越 FFI。
 * 许可证：GPL-3.0-or-later
 */
#ifndef OTOHA_UI_RENDERER_H
#define OTOHA_UI_RENDERER_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct OtohaUiRenderer OtohaUiRenderer;

typedef enum OtohaUiTheme {
  OTOHA_UI_THEME_DARK = 0,
  OTOHA_UI_THEME_LIGHT = 1,
  OTOHA_UI_THEME_SAKURA_DARK = 2,
  OTOHA_UI_THEME_SAKURA_LIGHT = 3,
} OtohaUiTheme;

typedef struct OtohaUiConfig {
  uint8_t theme;            /**< OtohaUiTheme */
  uint8_t reduced_motion;   /**< 1=减弱动态效果（瞬切） */
  float font_size_px;       /**< 逻辑像素字号（默认 17.5，钳制 11.0..=28.0） */
  float scale_factor;       /**< HiDPI 缩放因子（默认 1.0，钳制 0.75..=4.0） */
  uint32_t max_logical_w;   /**< 预编辑/候选窗最大逻辑宽度（0=默认 920px，防长句溢出屏幕） */
} OtohaUiConfig;

typedef enum OtohaUiMotionTier {
  OTOHA_UI_MOTION_TIER_FULL = 0,
  OTOHA_UI_MOTION_TIER_LITE = 1,
  OTOHA_UI_MOTION_TIER_REDUCED = 2,
} OtohaUiMotionTier;

void otoha_ui_set_motion_tier(OtohaUiRenderer *ui, uint8_t tier);

typedef struct OtohaUiCandidateInput {
  const char *label_ptr;
  size_t label_len;
  const char *text_ptr;
  size_t text_len;
  const char *comment_ptr;
  size_t comment_len;
  size_t underline_start;   /**< 神经下划线 UTF-8 字节起点 */
  size_t underline_end;     /**< 神经下划线 UTF-8 字节终点（<= start 表示无下划线） */
} OtohaUiCandidateInput;

typedef struct OtohaUiSnapshotInput {
  const char *preedit_ptr;
  size_t preedit_len;
  int32_t preedit_cursor;   /**< 候选窗顶部预编辑光标 UTF-8 字节偏移；<0 表示不绘制光标 */
  const char *aux_up_ptr;
  size_t aux_up_len;
  const char *aux_down_ptr;
  size_t aux_down_len;
  const OtohaUiCandidateInput *candidates;
  size_t candidate_count;
  int32_t cursor_index;     /**< 当前页高亮候选下标；<0 表示无高亮 */
  int32_t page_index;       /**< 当前候选页下标（0 起）；<0 表示未知 */
  uint8_t has_prev_page;
  uint8_t has_next_page;
  uint8_t visible;          /**< 0=隐藏候选窗（进入 75ms 极短淡出） */
} OtohaUiSnapshotInput;

typedef struct OtohaUiFrameMetrics {
  uint32_t logical_w;
  uint32_t logical_h;
  uint32_t buffer_w;        /**< ceil(logical_w * scale_factor) */
  uint32_t buffer_h;        /**< ceil(logical_h * scale_factor) */
  int32_t anchor_offset_x;  /**< 左侧阴影外边距（逻辑像素，用于贴合光标） */
  int32_t anchor_offset_y;  /**< 顶部阴影外边距（逻辑像素） */
  uint8_t visible;          /**< 1=应当显示窗口，0=可隐藏 */
  uint8_t needs_next_frame; /**< 1=动效尚未收敛，需继续请求下一帧 */
} OtohaUiFrameMetrics;

/** 创建渲染器实例（自动初始化系统字体库缓存）。 */
OtohaUiRenderer *otoha_ui_new(void);

/** 销毁渲染器实例（NULL 安全）。 */
void otoha_ui_free(OtohaUiRenderer *ui);

/** 更新视觉与缩放配置（仅在字段变化时触发重新排版）。 */
void otoha_ui_set_config(OtohaUiRenderer *ui, const OtohaUiConfig *cfg);

/** 推送最新候选框快照并推进动效状态机（now_ms 为单调毫秒时钟）。 */
void otoha_ui_update_snapshot(OtohaUiRenderer *ui,
                              const OtohaUiSnapshotInput *snap,
                              uint64_t now_ms);

/** 立即隐藏并清空动效状态（跳过退场淡出，用于挂起切回经典 UI）。 */
void otoha_ui_reset_immediate(OtohaUiRenderer *ui);

/** 测算当前时刻的窗口逻辑尺寸、物理缓冲尺寸及是否还需下一帧。 */
OtohaUiFrameMetrics otoha_ui_measure(OtohaUiRenderer *ui, uint64_t now_ms);

/** 光栅化当前帧并写入预乘 BGRA8888 缓冲（兼容 Wayland WL_SHM_FORMAT_ARGB8888 与 XCB 32-bit）。
 *  返回 true 表示动效仍在进行、需要继续请求下一帧。 */
bool otoha_ui_render_bgra(OtohaUiRenderer *ui,
                          uint64_t now_ms,
                          uint8_t *dst_bgra,
                          uint32_t width,
                          uint32_t height,
                          uint32_t stride_bytes);

/** 命中测试（传入相对于窗口左上角的逻辑像素坐标）：
 *  返回 >= 0 为候选下标，-2 为上一页按钮，-3 为下一页按钮，-1 为未命中。 */
int32_t otoha_ui_hit_test(const OtohaUiRenderer *ui, float logical_x, float logical_y);

typedef enum OtohaUiExitReason {
  OTOHA_UI_EXIT_CANCEL = 0,
  OTOHA_UI_EXIT_COMMIT = 1,
} OtohaUiExitReason;

/** 更新鼠标悬停目标（取值同 hit_test）；仅当悬停项变化时返回 true 提示后端重绘。 */
bool otoha_ui_set_hover(OtohaUiRenderer *ui, int32_t hit_index);

/** 更新鼠标悬停目标并传入单调毫秒时间戳，驱动 85ms 交叉淡入淡出过渡。 */
bool otoha_ui_set_hover_at(OtohaUiRenderer *ui, int32_t hit_index, uint64_t now_ms);

/** 设定下一次退场语义（OtohaUiExitReason，单次生效：Cancel 轻沉 / Commit 微上浮）。 */
void otoha_ui_set_next_exit_reason(OtohaUiRenderer *ui, uint8_t reason);

/** TODO(auto-punct-v1): 预留单行候选框句末幽灵标点 UTF-8 覆盖（NULL/0 清空）。 */
void otoha_ui_set_ghost_punct(OtohaUiRenderer *ui,
                              const char *utf8_ptr,
                              size_t utf8_len);

/* ===== 二维多粒度词组修订矩阵 C99 ABI（零拷贝借用切片） ===== */

typedef enum OtohaUiMatrixZone {
  OTOHA_UI_MATRIX_ZONE_HEADER_ROW0 = 0,
  OTOHA_UI_MATRIX_ZONE_WORD_ROWS = 1,
  OTOHA_UI_MATRIX_ZONE_CHAR_ROWS = 2,
} OtohaUiMatrixZone;

typedef enum OtohaUiMatrixHitKind {
  OTOHA_UI_MATRIX_HIT_NONE = 0,
  OTOHA_UI_MATRIX_HIT_HEADER_ROW0 = 1,
  OTOHA_UI_MATRIX_HIT_WORD_CELL = 2,
  OTOHA_UI_MATRIX_HIT_CHAR_CELL = 3,
  OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP = 4,
  OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN = 5,
  OTOHA_UI_MATRIX_HIT_VIEWPORT_PREV = 6,
  OTOHA_UI_MATRIX_HIT_VIEWPORT_NEXT = 7,
} OtohaUiMatrixHitKind;

typedef struct OtohaUiUtf8Slice {
  const char *ptr;
  size_t len;
} OtohaUiUtf8Slice;

/** 二维矩阵上半区的单个词块列簇（跨越 col_start..col_end 个音节列）。 */
typedef struct OtohaUiMatrixChunk {
  uint32_t col_start;
  uint32_t col_end;
  const char *current_text_ptr;
  size_t current_text_len;
  float min_margin;
  uint8_t pinned;
  uint8_t explicit_pin;
  const OtohaUiUtf8Slice *alt_words;
  size_t alt_word_count;
} OtohaUiMatrixChunk;

/** 二维矩阵下半区的单个音节窄列（支持每列独立纵向滚动）。 */
typedef struct OtohaUiMatrixCharCol {
  uint32_t col_idx;
  const char *current_char_ptr;
  size_t current_char_len;
  float margin;
  uint8_t pinned;
  uint32_t scroll_offset;
  const OtohaUiUtf8Slice *alt_chars;
  size_t alt_char_count;
} OtohaUiMatrixCharCol;

/** 二维矩阵完整帧输入快照（仅 borrowed 指针，调用期间有效即可）。 */
typedef struct OtohaUiMatrixState {
  const char *preedit_ptr;
  size_t preedit_len;
  int32_t preedit_cursor;           /**< UTF-8 字节偏移；<0 不绘制光标 */
  const char *aux_up_ptr;
  size_t aux_up_len;
  const char *ghost_punct_ptr;      /**< TODO(auto-punct-v1): 可选句末幽灵标点 UTF-8 */
  size_t ghost_punct_len;
  const OtohaUiMatrixChunk *chunks;
  size_t chunk_count;
  const OtohaUiMatrixCharCol *char_cols;
  size_t char_col_count;
  uint32_t word_row_count;          /**< WordRows 行数（0..=3） */
  uint32_t visible_char_rows;       /**< 单字区可视行数（0 表示默认 4） */
  uint8_t focus_zone;               /**< OtohaUiMatrixZone */
  uint32_t focus_col_idx;           /**< 当前聚焦音节列 */
  uint32_t focus_row_in_zone;       /**< 区域内行下标 */
  float low_margin_threshold;       /**< 未锁低置信琥珀虚线阈值（<=0 表示默认 0.35） */
  uint8_t visible;                  /**< 0=隐藏/退场（90ms ease-in） */
} OtohaUiMatrixState;

/** 二维鼠标命中结果。 */
typedef struct OtohaUiMatrixHit {
  uint8_t kind;                     /**< OtohaUiMatrixHitKind */
  uint32_t chunk_idx;               /**< HeaderRow0 / WordCell 有效 */
  uint32_t col_idx;                 /**< HeaderRow0 / WordCell / CharCell / ColScroll* 有效 */
  uint32_t row_in_zone;             /**< WordCell / CharCell 有效（CharCell 为可视行 0..4） */
} OtohaUiMatrixHit;

/** 推送最新二维矩阵快照并推进动效状态机（自动切换至矩阵渲染模式）。 */
void otoha_ui_update_matrix(OtohaUiRenderer *ui,
                            const OtohaUiMatrixState *state,
                            uint64_t now_ms);

/** 测算二维矩阵当前时刻的窗口逻辑尺寸、物理缓冲尺寸及是否还需下一帧。 */
OtohaUiFrameMetrics otoha_ui_measure_matrix(OtohaUiRenderer *ui, uint64_t now_ms);

/** 光栅化当前二维矩阵帧并写入预乘 BGRA8888 缓冲。返回 true 表示动效仍在进行。 */
bool otoha_ui_render_matrix_bgra(OtohaUiRenderer *ui,
                                 uint64_t now_ms,
                                 uint8_t *dst_bgra,
                                 uint32_t width,
                                 uint32_t height,
                                 uint32_t stride_bytes);

/** 便捷函数：更新矩阵快照并立即测算/光栅化至预乘 BGRA8888 缓冲。 */
bool otoha_ui_render_matrix(OtohaUiRenderer *ui,
                            const OtohaUiMatrixState *state,
                            uint64_t now_ms,
                            uint8_t *dst_bgra,
                            uint32_t width,
                            uint32_t height,
                            uint32_t stride_bytes,
                            OtohaUiFrameMetrics *out_metrics);

/** 二维矩阵鼠标命中测试（传入相对于窗口左上角的逻辑像素坐标）。 */
OtohaUiMatrixHit otoha_ui_matrix_hit_test(const OtohaUiRenderer *ui,
                                          float logical_x,
                                          float logical_y);

/** 更新二维矩阵鼠标悬停目标；仅当悬停目标变化时返回 true 提示后端重绘。 */
bool otoha_ui_matrix_set_hover(OtohaUiRenderer *ui, const OtohaUiMatrixHit *hit);

/** 更新二维矩阵鼠标悬停目标并传入单调毫秒时间戳，驱动 85ms 交叉淡入淡出过渡。 */
bool otoha_ui_matrix_set_hover_at(OtohaUiRenderer *ui,
                                  const OtohaUiMatrixHit *hit,
                                  uint64_t now_ms);

#ifdef __cplusplus
}
#endif

#endif /* OTOHA_UI_RENDERER_H */

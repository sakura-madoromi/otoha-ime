/* 同进程 dlsym 零拷贝二维矩阵桥接 C99 ABI（供 libotoha.so 导出、libotohaui.so 动态读取）。
 * 零堆分配、零外部库依赖。
 * 许可证：GPL-3.0-or-later
 */
#ifndef OTOHA_MATRIX_BRIDGE_H
#define OTOHA_MATRIX_BRIDGE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct OtohaBridgeStrView {
  const char *ptr;
  size_t len;
} OtohaBridgeStrView;

typedef struct OtohaBridgeMatrixInfo {
  bool active;
  uint8_t zone;
  size_t col_idx;
  size_t row_in_zone;
  size_t word_row_count;
  size_t chunk_count;
  size_t col_count;
  float low_margin_threshold;
  bool auto_punct_ghost_enabled;
} OtohaBridgeMatrixInfo;

typedef struct OtohaBridgeMatrixChunk {
  size_t col_start;
  size_t col_end;
  OtohaBridgeStrView current_text;
  float min_margin;
  bool pinned;
  bool explicit_pin;
  size_t alt_words_len;
} OtohaBridgeMatrixChunk;

typedef struct OtohaBridgeMatrixCol {
  size_t col_idx;
  OtohaBridgeStrView current_char;
  float margin;
  bool pinned;
  size_t scroll_offset;
  size_t alt_chars_len;
} OtohaBridgeMatrixCol;

/* 由 libotoha.so 以默认符号可见性导出（void* ic 为 fcitx::InputContext*）。 */
#define OTOHA_BRIDGE_SYM_IS_ACTIVE "otoha_bridge_matrix_is_active"
#define OTOHA_BRIDGE_SYM_INFO "otoha_bridge_matrix_info"
#define OTOHA_BRIDGE_SYM_CHUNK_AT "otoha_bridge_matrix_chunk_at"
#define OTOHA_BRIDGE_SYM_CHUNK_ALT_AT "otoha_bridge_matrix_chunk_alt_at"
#define OTOHA_BRIDGE_SYM_COL_AT "otoha_bridge_matrix_col_at"
#define OTOHA_BRIDGE_SYM_COL_ALT_AT "otoha_bridge_matrix_col_alt_at"
#define OTOHA_BRIDGE_SYM_CLICK_CELL "otoha_bridge_matrix_click_cell"
#define OTOHA_BRIDGE_SYM_SCROLL_COL "otoha_bridge_matrix_scroll_col"
#define OTOHA_BRIDGE_SYM_MOVE_COL "otoha_bridge_matrix_move_col"
#define OTOHA_BRIDGE_SYM_GHOST_PUNCT "otoha_bridge_ghost_punct"

typedef bool (*OtohaBridgeIsActiveFn)(void *ic);
typedef bool (*OtohaBridgeInfoFn)(void *ic, OtohaBridgeMatrixInfo *out);
typedef bool (*OtohaBridgeChunkAtFn)(void *ic, size_t chunk_idx, OtohaBridgeMatrixChunk *out);
typedef OtohaBridgeStrView (*OtohaBridgeChunkAltAtFn)(void *ic, size_t chunk_idx, size_t alt_idx);
typedef bool (*OtohaBridgeColAtFn)(void *ic, size_t col_idx, OtohaBridgeMatrixCol *out);
typedef OtohaBridgeStrView (*OtohaBridgeColAltAtFn)(void *ic, size_t col_idx, size_t alt_idx);
typedef bool (*OtohaBridgeClickCellFn)(void *ic, uint8_t zone, size_t col_idx, size_t row_in_zone,
                                       bool shift_held);
typedef bool (*OtohaBridgeScrollColFn)(void *ic, size_t col_idx, int32_t delta);
typedef bool (*OtohaBridgeMoveColFn)(void *ic, int32_t delta);
/* TODO(auto-punct-v1): 返回当前首选候选句末幽灵标点 UTF-8 视图（无则返回空）。 */
typedef OtohaBridgeStrView (*OtohaBridgeGhostPunctFn)(void *ic);

#ifdef __cplusplus
}
#endif

#endif /* OTOHA_MATRIX_BRIDGE_H */

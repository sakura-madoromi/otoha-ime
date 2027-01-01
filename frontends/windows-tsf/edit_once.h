// 同步 TSF 编辑请求只允许执行一次。每个请求单独持有状态，不按文本或时间去重。
// 许可证：GPL-3.0-or-later
#pragma once
#include <windows.h>

namespace otoha {
class EditOnce {
 public:
  template <typename Apply>
  HRESULT run(Apply apply) {
    // TSF 在宿主 UI 线程调用。先占用请求，再调用可能重入的 COM 接口。
    if (started_) return result_;
    started_ = true;
    result_ = apply();
    return result_;
  }
  // TF_ES_SYNC 返回后，迟到的回调不得再访问选区。
  void finish() { started_ = true; }

 private:
  bool started_ = false;
  HRESULT result_ = E_UNEXPECTED;
};
}  // namespace otoha

// Otoha Fcitx5 笔记本电源与 TLP 性能档位探测模块（纯 C++20，零子进程 fork）。
// 许可证：GPL-3.0-or-later
#pragma once

#include <cstdint>
#include <filesystem>
#include <optional>

namespace otoha::fcitx5_ui {

/// 候选框动效偏好模式（与 Otoha Studio 的 studio_ui.json 配置对齐）。
enum class UiMotionMode : uint8_t {
  Auto = 0,
  Full = 1,
  Reduced = 2,
};

/// 电源状态采样来源。
enum class PowerSourceKind : uint8_t {
  DesktopOrUnknown = 0,
  TlpProfile = 1,
  SysfsPowerSupply = 2,
};

/// 电源性能档位语义。
enum class PowerPerformanceLevel : uint8_t {
  Performance = 0,
  Balanced = 1,
  PowerSaver = 2,
};

/// 单次电源状态探测结果。
struct PowerSample {
  bool is_laptop = false;
  PowerSourceKind source = PowerSourceKind::DesktopOrUnknown;
  PowerPerformanceLevel level = PowerPerformanceLevel::Performance;

  bool operator==(const PowerSample&) const = default;
};

/// Linux 笔记本识别与电源性能档位探针（优先 TLP 运行态，回退 sysfs 交流电源）。
class PowerMonitor {
 public:
  /// 使用默认系统路径（sysfs_root = "/sys", tlp_run_dir = "/run/tlp"）。
  PowerMonitor();

  /// 使用自定义路径构造，便于单元测试注入模拟 sysfs 与 TLP 运行态目录。
  PowerMonitor(std::filesystem::path sysfs_root, std::filesystem::path tlp_run_dir);

  /// 当前宿主设备是否被识别为笔记本/便携设备。
  bool isLaptop() const;

  /// 执行一次无异常、零 fork 的电源档位采样。
  PowerSample sample() const;

 private:
  bool detectLaptop() const;
  std::optional<PowerPerformanceLevel> sampleFromTlp() const;
  PowerPerformanceLevel sampleFromSysfs() const;

  std::filesystem::path sysfs_root_;
  std::filesystem::path tlp_run_dir_;
  bool is_laptop_ = false;
};

/// 结合用户动效偏好与当前电源采样结果，解析实际生效动效档位。
/// 返回值与 OTOHA_UI_MOTION_TIER_* 严格一致：0 = Full，1 = Lite，2 = Reduced。
uint8_t resolveEffectiveMotionTier(UiMotionMode mode, const PowerSample& sample);

/// 返回电源采样来源的可读名称（用于日志输出）。
const char* powerSourceKindName(PowerSourceKind kind);

/// 返回电源性能档位的可读名称（用于日志输出）。
const char* powerPerformanceLevelName(PowerPerformanceLevel level);

/// 返回动效档位数值对应的可读名称（用于日志输出）。
const char* motionTierName(uint8_t tier);

}  // namespace otoha::fcitx5_ui

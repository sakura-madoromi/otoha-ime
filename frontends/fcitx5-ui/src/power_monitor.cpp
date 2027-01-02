// Otoha Fcitx5 笔记本电源与 TLP 性能档位探测实现（纯 C++20，零子进程 fork）。
// 许可证：GPL-3.0-or-later
#include "power_monitor.h"

#include <algorithm>
#include <array>
#include <charconv>
#include <fstream>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace otoha::fcitx5_ui {

namespace {

/// SMBIOS 笔记本与便携设备机箱类型编号：
/// 8=Portable, 9=Laptop, 10=Notebook, 11=Hand Held,
/// 14=Sub Notebook, 30=Tablet, 31=Convertible, 32=Detachable。
constexpr std::array<uint32_t, 8> kLaptopChassisTypes = {8, 9, 10, 11, 14, 30, 31, 32};

/// 外设电源/电池名称黑名单片段，防止无线鼠标、手柄等外设电池干扰系统判定。
constexpr std::array<std::string_view, 6> kPeripheralNameDenylist = {
    "hidpp_battery",       "hid-",        "controller-battery-",
    "controller_battery_", "sbs-charger", "qcom-battmgr-ac",
};

std::string_view trimAscii(std::string_view sv) {
  constexpr std::string_view kWs = " \t\r\n";
  const size_t start = sv.find_first_not_of(kWs);
  if (start == std::string_view::npos) return {};
  return sv.substr(start, sv.find_last_not_of(kWs) - start + 1);
}

std::string toLowerAscii(std::string_view sv) {
  std::string out;
  out.reserve(sv.size());
  for (unsigned char ch : sv) {
    out.push_back((ch >= 'A' && ch <= 'Z') ? static_cast<char>(ch - 'A' + 'a')
                                           : static_cast<char>(ch));
  }
  return out;
}

std::optional<uint32_t> parseStrictUint(std::string_view sv) {
  sv = trimAscii(sv);
  if (sv.empty() || sv.front() < '0' || sv.front() > '9') return std::nullopt;
  uint32_t value = 0;
  const char* end = sv.data() + sv.size();
  const auto res = std::from_chars(sv.data(), end, value, 10);
  if (res.ec != std::errc{} || res.ptr != end) return std::nullopt;
  return value;
}

std::optional<std::string> readSmallFile(const std::filesystem::path& path,
                                         size_t max_bytes = 4096) {
  try {
    std::error_code ec;
    if (std::filesystem::is_directory(path, ec) || ec) return std::nullopt;
    std::ifstream ifs(path, std::ios::binary);
    if (!ifs.is_open()) return std::nullopt;
    std::string buf(max_bytes, '\0');
    ifs.read(buf.data(), static_cast<std::streamsize>(max_bytes));
    if (ifs.bad() || (ifs.fail() && !ifs.eof())) return std::nullopt;
    buf.resize(static_cast<size_t>(ifs.gcount()));
    return buf;
  } catch (...) {
    return std::nullopt;
  }
}

std::optional<std::string> readTrimmedFile(const std::filesystem::path& path) {
  auto raw = readSmallFile(path);
  return raw ? std::optional<std::string>(trimAscii(*raw)) : std::nullopt;
}

bool isPeripheralPowerSupply(const std::filesystem::path& entry_path) {
  const std::string lower_name = toLowerAscii(entry_path.filename().string());
  for (std::string_view blocked : kPeripheralNameDenylist) {
    if (lower_name.find(blocked) != std::string::npos) return true;
  }
  auto scope = readTrimmedFile(entry_path / "scope");
  return scope.has_value() && *scope == "Device";
}

/// 遍历 sysfs 下非外设的电源目录，捕获所有 filesystem 异常以保证绝不抛出。
template <typename Callback>
void forEachSystemPowerSupply(const std::filesystem::path& sysfs_root, Callback&& cb) {
  try {
    const auto ps_dir = sysfs_root / "class" / "power_supply";
    std::error_code ec;
    std::filesystem::directory_iterator it(
        ps_dir, std::filesystem::directory_options::skip_permission_denied, ec);
    for (; !ec && it != std::filesystem::directory_iterator(); it.increment(ec)) {
      const auto entry_path = it->path();
      std::error_code entry_ec;
      if (!std::filesystem::is_directory(entry_path, entry_ec) || entry_ec) continue;
      if (isPeripheralPowerSupply(entry_path)) continue;
      if (!cb(entry_path)) break;
    }
  } catch (...) {
  }
}

/// 检查 /run/tlp/run.conf 中是否显式禁用 TLP（TLP_ENABLE="0" 或 TLP_ENABLE=0，忽略注释行）。
bool isTlpDisabledInRunConf(const std::filesystem::path& run_conf_path) {
  try {
    std::error_code ec;
    if (std::filesystem::is_directory(run_conf_path, ec) || ec) return false;
    std::ifstream ifs(run_conf_path);
    if (!ifs.is_open()) return false;
    bool disabled = false;
    std::string line;
    while (std::getline(ifs, line)) {
      std::string_view sv = trimAscii(line);
      if (sv.empty() || sv.front() == '#') continue;
      const size_t eq_pos = sv.find('=');
      if (eq_pos == std::string_view::npos) continue;
      if (trimAscii(sv.substr(0, eq_pos)) != "TLP_ENABLE") continue;
      std::string_view val = trimAscii(sv.substr(eq_pos + 1));
      if (!val.empty() && (val.front() == '"' || val.front() == '\'')) {
        const size_t close_pos = val.find(val.front(), 1);
        if (close_pos != std::string_view::npos) {
          val = trimAscii(val.substr(1, close_pos - 1));
        }
      } else if (const size_t hash_pos = val.find('#'); hash_pos != std::string_view::npos) {
        val = trimAscii(val.substr(0, hash_pos));
      }
      disabled = (val == "0");
    }
    return disabled;
  } catch (...) {
    return false;
  }
}

}  // namespace

PowerMonitor::PowerMonitor()
    : PowerMonitor(std::filesystem::path("/sys"), std::filesystem::path("/run/tlp")) {}

PowerMonitor::PowerMonitor(std::filesystem::path sysfs_root, std::filesystem::path tlp_run_dir)
    : sysfs_root_(std::move(sysfs_root)),
      tlp_run_dir_(std::move(tlp_run_dir)),
      is_laptop_(detectLaptop()) {}

bool PowerMonitor::isLaptop() const { return is_laptop_; }

PowerSample PowerMonitor::sample() const {
  if (!is_laptop_) {
    return PowerSample{false, PowerSourceKind::DesktopOrUnknown,
                       PowerPerformanceLevel::Performance};
  }
  if (auto tlp_level = sampleFromTlp(); tlp_level.has_value()) {
    return PowerSample{true, PowerSourceKind::TlpProfile, *tlp_level};
  }
  return PowerSample{true, PowerSourceKind::SysfsPowerSupply, sampleFromSysfs()};
}

bool PowerMonitor::detectLaptop() const {
  try {
    const auto chassis_path = sysfs_root_ / "devices" / "virtual" / "dmi" / "id" / "chassis_type";
    if (auto chassis = readTrimmedFile(chassis_path); chassis.has_value()) {
      if (auto code = parseStrictUint(*chassis); code.has_value()) {
        if (std::find(kLaptopChassisTypes.begin(), kLaptopChassisTypes.end(), *code) !=
            kLaptopChassisTypes.end()) {
          return true;
        }
        // DMI 明确为非笔记本机箱类型（非 0/2 Unknown）时直接判定为非笔记本。
        if (*code != 0 && *code != 2) return false;
      }
    }
  } catch (...) {
    return false;
  }

  // DMI 不可读或为 Unknown（0/2）时，回退检测是否存在系统级 Battery。
  bool has_system_battery = false;
  forEachSystemPowerSupply(sysfs_root_, [&](const std::filesystem::path& entry_path) {
    if (auto type = readTrimmedFile(entry_path / "type"); type.has_value() && *type == "Battery") {
      has_system_battery = true;
      return false;
    }
    return true;
  });
  return has_system_battery;
}

std::optional<PowerPerformanceLevel> PowerMonitor::sampleFromTlp() const {
  if (isTlpDisabledInRunConf(tlp_run_dir_ / "run.conf")) return std::nullopt;
  auto raw = readSmallFile(tlp_run_dir_ / "last_pwr", 512);
  if (!raw.has_value()) return std::nullopt;

  std::vector<uint32_t> tokens;
  std::string_view sv(*raw);
  constexpr std::string_view kWs = " \t\r\n";
  for (size_t pos = 0; pos < sv.size();) {
    const size_t start = sv.find_first_not_of(kWs, pos);
    if (start == std::string_view::npos) break;
    const size_t end = sv.find_first_of(kWs, start);
    const std::string_view tok =
        (end == std::string_view::npos) ? sv.substr(start) : sv.substr(start, end - start);
    auto parsed = parseStrictUint(tok);
    if (!parsed.has_value()) return std::nullopt;
    tokens.push_back(*parsed);
    pos = (end == std::string_view::npos) ? sv.size() : end;
  }
  if (tokens.empty()) return std::nullopt;

  if (tokens.size() >= 2) {
    // TLP 1.9+：<profile> <ps>，首列 0=Performance、1=Balanced、2=PowerSaver。
    switch (tokens[0]) {
      case 0: return PowerPerformanceLevel::Performance;
      case 1: return PowerPerformanceLevel::Balanced;
      case 2: return PowerPerformanceLevel::PowerSaver;
      default: return std::nullopt;
    }
  }
  // TLP <1.9：<ps>，单列 0=AC(Performance)、1=BAT(Balanced)。
  switch (tokens[0]) {
    case 0: return PowerPerformanceLevel::Performance;
    case 1: return PowerPerformanceLevel::Balanced;
    default: return std::nullopt;
  }
}

PowerPerformanceLevel PowerMonitor::sampleFromSysfs() const {
  bool has_ac_online = false;
  bool has_mains_offline = false;
  bool has_battery_discharging = false;
  bool has_battery_plugged_status = false;

  forEachSystemPowerSupply(sysfs_root_, [&](const std::filesystem::path& entry_path) {
    auto type = readTrimmedFile(entry_path / "type");
    if (!type.has_value()) return true;
    if (*type == "Mains") {
      if (auto online = readTrimmedFile(entry_path / "online"); online.has_value()) {
        if (*online == "1") has_ac_online = true;
        else if (*online == "0") has_mains_offline = true;
      }
    } else if (*type == "USB") {
      if (auto online = readTrimmedFile(entry_path / "online");
          online.has_value() && *online == "1") {
        has_ac_online = true;
      }
    } else if (*type == "Battery") {
      if (auto status = readTrimmedFile(entry_path / "status"); status.has_value()) {
        if (*status == "Discharging") {
          has_battery_discharging = true;
        } else if (*status == "Charging" || *status == "Full" || *status == "Not charging") {
          has_battery_plugged_status = true;
        }
      }
    }
    return true;
  });

  if (has_ac_online) return PowerPerformanceLevel::Performance;
  if (has_mains_offline) return PowerPerformanceLevel::Balanced;
  if (has_battery_discharging) return PowerPerformanceLevel::Balanced;
  if (has_battery_plugged_status) return PowerPerformanceLevel::Performance;
  return PowerPerformanceLevel::Performance;
}

uint8_t resolveEffectiveMotionTier(UiMotionMode mode, const PowerSample& sample) {
  switch (mode) {
    case UiMotionMode::Full: return 0;
    case UiMotionMode::Reduced: return 2;
    case UiMotionMode::Auto:
      if (!sample.is_laptop) return 0;
      switch (sample.level) {
        case PowerPerformanceLevel::Performance: return 0;
        case PowerPerformanceLevel::Balanced: return 1;
        case PowerPerformanceLevel::PowerSaver: return 2;
      }
      return 0;
  }
  return 0;
}

const char* powerSourceKindName(PowerSourceKind kind) {
  switch (kind) {
    case PowerSourceKind::DesktopOrUnknown: return "desktop_or_unknown";
    case PowerSourceKind::TlpProfile: return "tlp_profile";
    case PowerSourceKind::SysfsPowerSupply: return "sysfs_power_supply";
  }
  return "unknown";
}

const char* powerPerformanceLevelName(PowerPerformanceLevel level) {
  switch (level) {
    case PowerPerformanceLevel::Performance: return "performance";
    case PowerPerformanceLevel::Balanced: return "balanced";
    case PowerPerformanceLevel::PowerSaver: return "power_saver";
  }
  return "unknown";
}

const char* motionTierName(uint8_t tier) {
  switch (tier) {
    case 0: return "full";
    case 1: return "lite";
    case 2: return "reduced";
    default: return "unknown";
  }
}

}  // namespace otoha::fcitx5_ui

// Otoha Fcitx5 笔记本电源与 TLP 性能档位探测模块独立单元测试。
// 许可证：GPL-3.0-or-later
#include "power_monitor.h"

#include <sys/stat.h>
#include <unistd.h>

#include <atomic>
#include <cassert>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <string_view>

namespace {

using namespace otoha::fcitx5_ui;
namespace fs = std::filesystem;

/// 每次用例独立的临时沙箱目录，析构时恢复权限并自动清理。
class FakeEnv {
 public:
  FakeEnv() {
    static std::atomic<uint64_t> counter{0};
    const std::string name = "otoha_power_monitor_test_" + std::to_string(::getpid()) + "_" +
                             std::to_string(counter.fetch_add(1));
    root_ = fs::temp_directory_path() / name;
    fs::create_directories(sysfsRoot());
    fs::create_directories(tlpRunDir());
  }

  ~FakeEnv() {
    std::error_code ec;
    fs::remove_all(root_, ec);
  }

  fs::path root() const { return root_; }
  fs::path sysfsRoot() const { return root_ / "sys"; }
  fs::path tlpRunDir() const { return root_ / "run_tlp"; }

  fs::path writeFile(const fs::path& rel_path, std::string_view content) const {
    const fs::path full = root_ / rel_path;
    fs::create_directories(full.parent_path());
    std::ofstream ofs(full, std::ios::binary | std::ios::trunc);
    assert(ofs.is_open());
    ofs.write(content.data(), static_cast<std::streamsize>(content.size()));
    assert(ofs.good());
    return full;
  }

  void setChassisType(std::string_view value) const {
    writeFile("sys/devices/virtual/dmi/id/chassis_type", value);
  }

  void addPowerSupply(std::string_view name, std::string_view type,
                      std::string_view scope = {}, std::string_view online = {},
                      std::string_view status = {}) const {
    const fs::path base = fs::path("sys/class/power_supply") / std::string(name);
    writeFile(base / "type", type);
    if (!scope.empty()) writeFile(base / "scope", scope);
    if (!online.empty()) writeFile(base / "online", online);
    if (!status.empty()) writeFile(base / "status", status);
  }

  fs::path setTlpRunConf(std::string_view content) const {
    return writeFile("run_tlp/run.conf", content);
  }
  fs::path setTlpLastPwr(std::string_view content) const {
    return writeFile("run_tlp/last_pwr", content);
  }

 private:
  fs::path root_;
};

void testDesktopDetection() {
  const PowerSample kDesktop{false, PowerSourceKind::DesktopOrUnknown,
                             PowerPerformanceLevel::Performance};

  // 台式机 DMI=3 无电池，即使存在 TLP last_pwr 也不应判定为笔记本。
  {
    FakeEnv env;
    env.setChassisType("3\n");
    env.setTlpLastPwr("2 1\n");
    PowerMonitor mon(env.sysfsRoot(), env.tlpRunDir());
    assert(!mon.isLaptop());
    assert(mon.sample() == kDesktop);
  }

  // 台式机 DMI=3 且插入无线鼠标电池（hidpp_battery_0, scope=Device）不误判。
  {
    FakeEnv env;
    env.setChassisType("3\n");
    env.addPowerSupply("hidpp_battery_0", "Battery\n", "Device\n", "1\n", "Discharging\n");
    PowerMonitor mon(env.sysfsRoot(), env.tlpRunDir());
    assert(!mon.isLaptop());
    assert(mon.sample() == kDesktop);
  }

  // 其他明确非笔记本机箱类型（Low Profile Desktop / Mini Tower / Tower）。
  for (std::string_view code : {"4\n", "6\n", "7\n"}) {
    FakeEnv env;
    env.setChassisType(code);
    env.addPowerSupply("BAT0", "Battery\n", "System\n", "", "Discharging\n");
    assert(!PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).isLaptop());
  }

  // 全部笔记本/便携机箱类型均识别为笔记本。
  for (std::string_view code : {"8\n", "9\n", "10\n", "11\n", "14\n", "30\n", "31\n", "32\n"}) {
    FakeEnv env;
    env.setChassisType(code);
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).isLaptop());
  }
}

void testDmiFallbackAndPeripheralFilter() {
  // DMI 缺失且仅有外设电池（黑名单名或 scope=Device）时不误判为笔记本。
  {
    FakeEnv env;
    env.addPowerSupply("hidpp_battery_0", "Battery\n", "Device\n", "1\n", "Discharging\n");
    env.addPowerSupply("hid-dc:2c:26-battery", "Battery\n", "", "", "Discharging\n");
    env.addPowerSupply("controller-battery-0", "Battery\n", "", "", "Discharging\n");
    env.addPowerSupply("controller_battery_1", "Battery\n", "", "", "Discharging\n");
    env.addPowerSupply("sbs-charger", "Battery\n", "", "", "Discharging\n");
    env.addPowerSupply("qcom-battmgr-ac", "Battery\n", "", "", "Discharging\n");
    env.addPowerSupply("custom_bt_mouse", "Battery\n", "Device\n", "", "Discharging\n");
    assert(!PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).isLaptop());
  }

  // DMI 缺失及 Unknown（0/2）回退至系统 BAT0 判定笔记本，忽略 hidpp_battery_0。
  for (std::string_view dmi_val : {"", "0\n", "2\n"}) {
    FakeEnv env;
    if (!dmi_val.empty()) env.setChassisType(dmi_val);
    env.addPowerSupply("hidpp_battery_0", "Battery\n", "Device\n", "1\n", "Discharging\n");
    env.addPowerSupply("BAT0", "Battery\n", "", "", "Discharging\n");
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).isLaptop());
  }
}

void testTlpTwoColumnAndSingleColumn() {
  struct Case {
    std::string_view last_pwr;
    PowerPerformanceLevel expected;
  };
  // TLP 1.9+ 两列（含插电手动省电档 2 0 仍尊重 TLP）。
  for (const Case tc : {Case{"0 0\n", PowerPerformanceLevel::Performance},
                        Case{"1 1\n", PowerPerformanceLevel::Balanced},
                        Case{"2 1\n", PowerPerformanceLevel::PowerSaver},
                        Case{"2 0\n", PowerPerformanceLevel::PowerSaver}}) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "1\n");
    env.setTlpRunConf("TLP_ENABLE=\"1\"\n");
    env.setTlpLastPwr(tc.last_pwr);
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::TlpProfile, tc.expected}));
  }

  // TLP <1.9 单列格式。
  for (const Case tc : {Case{"0\n", PowerPerformanceLevel::Performance},
                        Case{"1\n", PowerPerformanceLevel::Balanced}}) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.setTlpLastPwr(tc.last_pwr);
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::TlpProfile, tc.expected}));
  }

  // run.conf 中注释掉的 TLP_ENABLE="0" 不应禁用 TLP。
  {
    FakeEnv env;
    env.setChassisType("10\n");
    env.setTlpRunConf("# TLP_ENABLE=\"0\"\n  # TLP_ENABLE=0\nTLP_ENABLE=\"1\"\n");
    env.setTlpLastPwr("2 1\n");
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::TlpProfile, PowerPerformanceLevel::PowerSaver}));
  }
}

void testTlpFallbackToSysfs() {
  // TLP_ENABLE="0" 或 TLP_ENABLE=0 时跳过 TLP 回退 sysfs。
  for (std::string_view conf : {"TLP_ENABLE=\"0\"\n", "TLP_ENABLE=0 # disabled\n"}) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "1\n");
    env.setTlpRunConf(conf);
    env.setTlpLastPwr("2 1\n");
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::SysfsPowerSupply,
                        PowerPerformanceLevel::Performance}));
  }

  // last_pwr 缺失、非法文本、越界值（3 1、255 128、单列 2）正确回退 sysfs。
  for (std::string_view bad :
       {"", "not_a_number\n", "2 invalid\n", "3 1\n", "255 128\n", "2\n"}) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "0\n");
    env.setTlpRunConf("TLP_ENABLE=\"1\"\n");
    if (!bad.empty()) env.setTlpLastPwr(bad);
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::SysfsPowerSupply,
                        PowerPerformanceLevel::Balanced}));
  }

  // 非 root 用户下验证 last_pwr 权限不可读时静默回退 sysfs 且不抛异常。
  if (::geteuid() != 0) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "0\n");
    const fs::path lp = env.setTlpLastPwr("2 1\n");
    assert(::chmod(lp.c_str(), 0) == 0);
    const PowerSample s = PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample();
    (void)::chmod(lp.c_str(), 0644);
    assert(s == (PowerSample{true, PowerSourceKind::SysfsPowerSupply,
                             PowerPerformanceLevel::Balanced}));
  }
}

void testSysfsFallback() {
  const auto expectSysfs = [](const FakeEnv& env, PowerPerformanceLevel expected) {
    assert(PowerMonitor(env.sysfsRoot(), env.tlpRunDir()).sample() ==
           (PowerSample{true, PowerSourceKind::SysfsPowerSupply, expected}));
  };

  // Mains online=1 -> Performance。
  {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "1\n");
    env.addPowerSupply("BAT0", "Battery\n", "", "", "Charging\n");
    expectSysfs(env, PowerPerformanceLevel::Performance);
  }

  // Mains online=0 + USB (scope=System) online=1（Type-C PD 充电）-> Performance。
  {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "0\n");
    env.addPowerSupply("ucsi-source-psy-USBC000:001", "USB\n", "System\n", "1\n");
    env.addPowerSupply("ucsi-source-psy-USBC000:002", "USB\n", "System\n", "0\n");
    expectSysfs(env, PowerPerformanceLevel::Performance);
  }

  // Mains online=0 + USB online=0（外设 Device online=1 不干扰）-> Balanced。
  {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("ADP1", "Mains\n", "", "0\n");
    env.addPowerSupply("ucsi-source-psy-USBC000:001", "USB\n", "System\n", "0\n");
    env.addPowerSupply("hidpp_battery_0", "Battery\n", "Device\n", "1\n", "Discharging\n");
    expectSysfs(env, PowerPerformanceLevel::Balanced);
  }

  // 仅 BAT0 场景：Discharging -> Balanced；Charging / Full / Not charging -> Performance。
  struct BatCase {
    std::string_view status;
    PowerPerformanceLevel expected;
  };
  for (const BatCase tc : {BatCase{"Discharging\n", PowerPerformanceLevel::Balanced},
                           BatCase{"Charging\n", PowerPerformanceLevel::Performance},
                           BatCase{"Full\n", PowerPerformanceLevel::Performance},
                           BatCase{"Not charging\n", PowerPerformanceLevel::Performance}}) {
    FakeEnv env;
    env.setChassisType("10\n");
    env.addPowerSupply("BAT0", "Battery\n", "", "", tc.status);
    expectSysfs(env, tc.expected);
  }

  // 无任何 power_supply 条目时保守返回 Performance。
  {
    FakeEnv env;
    env.setChassisType("10\n");
    expectSysfs(env, PowerPerformanceLevel::Performance);
  }
}

void testResolveEffectiveMotionTierMatrix() {
  const PowerSample desktop_perf{false, PowerSourceKind::DesktopOrUnknown,
                                 PowerPerformanceLevel::Performance};
  const PowerSample desktop_sav{false, PowerSourceKind::DesktopOrUnknown,
                                PowerPerformanceLevel::PowerSaver};
  const PowerSample lap_perf{true, PowerSourceKind::TlpProfile, PowerPerformanceLevel::Performance};
  const PowerSample lap_bal{true, PowerSourceKind::TlpProfile, PowerPerformanceLevel::Balanced};
  const PowerSample lap_sav{true, PowerSourceKind::TlpProfile, PowerPerformanceLevel::PowerSaver};

  for (const PowerSample& s : {desktop_perf, desktop_sav, lap_perf, lap_bal, lap_sav}) {
    assert(resolveEffectiveMotionTier(UiMotionMode::Full, s) == 0);
    assert(resolveEffectiveMotionTier(UiMotionMode::Reduced, s) == 2);
  }
  assert(resolveEffectiveMotionTier(UiMotionMode::Auto, desktop_perf) == 0);
  assert(resolveEffectiveMotionTier(UiMotionMode::Auto, desktop_sav) == 0);
  assert(resolveEffectiveMotionTier(UiMotionMode::Auto, lap_perf) == 0);
  assert(resolveEffectiveMotionTier(UiMotionMode::Auto, lap_bal) == 1);
  assert(resolveEffectiveMotionTier(UiMotionMode::Auto, lap_sav) == 2);

  assert(std::strcmp(powerSourceKindName(PowerSourceKind::DesktopOrUnknown), "desktop_or_unknown") ==
         0);
  assert(std::strcmp(powerSourceKindName(PowerSourceKind::TlpProfile), "tlp_profile") == 0);
  assert(std::strcmp(powerSourceKindName(PowerSourceKind::SysfsPowerSupply), "sysfs_power_supply") ==
         0);
  assert(std::strcmp(powerPerformanceLevelName(PowerPerformanceLevel::Performance), "performance") ==
         0);
  assert(std::strcmp(powerPerformanceLevelName(PowerPerformanceLevel::Balanced), "balanced") == 0);
  assert(std::strcmp(powerPerformanceLevelName(PowerPerformanceLevel::PowerSaver), "power_saver") ==
         0);
  assert(std::strcmp(motionTierName(0), "full") == 0);
  assert(std::strcmp(motionTierName(1), "lite") == 0);
  assert(std::strcmp(motionTierName(2), "reduced") == 0);
}

void testHostSmoke() {
  const PowerSample s = PowerMonitor().sample();
  const uint8_t tier = resolveEffectiveMotionTier(UiMotionMode::Auto, s);
  assert(tier <= 2);
  std::cout << "host_smoke: is_laptop=" << (s.is_laptop ? "true" : "false")
            << ", source=" << powerSourceKindName(s.source)
            << ", level=" << powerPerformanceLevelName(s.level)
            << ", auto_tier=" << motionTierName(tier) << "\n";
}

}  // namespace

int main() {
  testDesktopDetection();
  testDmiFallbackAndPeripheralFilter();
  testTlpTwoColumnAndSingleColumn();
  testTlpFallbackToSysfs();
  testSysfsFallback();
  testResolveEffectiveMotionTierMatrix();
  testHostSmoke();
  std::cout << "test_power_monitor passed\n";
  return 0;
}

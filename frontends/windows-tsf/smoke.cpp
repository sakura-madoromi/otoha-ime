// 许可证：GPL-3.0-or-later
#include <cstdio>
#include <string_view>

#include "client.h"
#define CHECK(expr)                                           \
  do {                                                        \
    if (!(expr)) {                                            \
      std::fprintf(stderr, "check failed at %d\n", __LINE__); \
      return 1;                                               \
    }                                                         \
  } while (0)

int main() {
  using otoha::sentencePrefix;
  if (sentencePrefix(L"我去这真神了\r\n可以可以，我试试修改") != L"可以可以，我试试修改" ||
      sentencePrefix(L"上一句！” 价格3.14，选") != L"价格3.14，选" ||
      sentencePrefix(L"甲。乙？") != L"" ||
      sentencePrefix(L"123.456") != L"123.456" ||
      sentencePrefix(std::wstring(80, L'字')).size() != 64 ||
      sentencePrefix(std::wstring(L"😀") + std::wstring(63, L'字')).size() != 63)
    return 1;

  using namespace otoha;
  InputMode mode;
  CHECK(!mode.english() && !mode.release(VK_SHIFT, true));
  mode.press(0, true);
  mode.press(1L << 30, true);
  CHECK(mode.release(VK_LSHIFT, true));
  CHECK(!mode.release(VK_LSHIFT, true));
  mode.press(0, true);
  mode.cancel();
  mode.press(1L << 30, true);
  CHECK(!mode.release(VK_RSHIFT, true));
  CHECK(!mode.passSeparator('3', 0, false, false));
  CHECK(mode.passSeparator(VK_OEM_PERIOD, '.', false, false));
  CHECK(!mode.passSeparator(VK_OEM_PERIOD, '.', false, false));
  CHECK(!mode.passSeparator(VK_NUMPAD2, 0, false, false));
  CHECK(mode.passSeparator(VK_OEM_1, ':', false, true));
  CHECK(!mode.passSeparator('1', '1', true, false));
  CHECK(!mode.passSeparator(VK_OEM_PERIOD, '.', false, false));
  mode.press(0, false);
  CHECK(!mode.release(VK_SHIFT, true));
  mode.press(0, true);
  CHECK(!mode.release(VK_SHIFT, false));
  CHECK(!mapKey('A', false, false, true));
  CHECK(!mapKey('K', true, true, false));
  CHECK(!mapKey(VK_RETURN, false, false, false));
  CHECK(mapKey(VK_SPACE, true, false, false) == 32);
  CHECK(mapKey('N', false, false, false) == 'n');
  CHECK(mapKey(VK_OEM_PLUS,false,false,false)=='=');
  CHECK(mapKey(VK_OEM_PLUS,true,true,false)=='+');
  CHECK(mapKey(VK_TAB,true,true,false)==0xa9);
  CHECK(!mapKey(VK_TAB,false,true,false));
  CHECK(!mapKey(VK_OEM_PLUS,false,false,true));
  Engine engine;
  CHECK(engine.start(nullptr) && engine.ready(15000));
  Result r;
  auto enter = [&](const std::string& keys) {
    for (auto c : keys)
      if (!engine.send(c, r) || !r.consumed) return false;
    return true;
  };
  CHECK(enter("nihao") && !r.preedit.empty() && !r.candidates.empty());
  const auto oldRevision = engine.revision();
  CHECK(enter(" ") && !r.commit.empty() && !engine.composing());
  CHECK(oldRevision != engine.revision());
  // 分两次点选，按候选文本定位，避免依赖特定模型给出的排序。
  auto click = [&](std::wstring_view text) -> BYTE {
    for (int page = 0; page < 10; ++page) {
      for (size_t pos = 0; pos < r.candidates.size();) {
        auto end = r.candidates.find(L'\n', pos);
        if (end == std::wstring::npos) end = r.candidates.size();
        if (end >= pos + 3 &&
            std::wstring_view(r.candidates).substr(pos + 3, end - pos - 3) == text)
          return static_cast<BYTE>(0x81 + r.candidates[pos + 1] - L'1');
        pos = end + 1;
      }
      if (!engine.send(6, r) || !r.consumed) break;
    }
    return 0;
  };
  for (int i = 0; i < 2; ++i) {
    CHECK(enter("hongwen"));
    BYTE prefix = click(L"红");
    CHECK(prefix && engine.send(prefix, r) && r.consumed && r.commit.empty() &&
          engine.composing());
    BYTE tail = click(L"温");
    CHECK(tail && engine.send(tail, r) && r.consumed && r.commit == L"红温" &&
          !engine.composing());
    CHECK(engine.send(tail, r) && r.commit.empty() && !engine.composing());
  }
  CHECK(enter("zhongguo1") && !r.commit.empty());
  CHECK(enter("=1+2*3 ") && r.commit==L"7");
  CHECK(enter("=37c>f ") && r.commit==L"98.6 °F");
  CHECK(enter("=fh1") && r.commit==L"「");
  CHECK(enter("date") && r.candidates.find(L"-") != std::wstring::npos);
  engine.reset();
  CHECK(enter("=sqrt(144) ") && r.commit==L"12");
  CHECK(enter("=pwd(20) ") && r.commit.size()==20);
  CHECK(enter("u+4e2d ") && r.commit==L"中");
  CHECK(enter("u+1f600\x81") && r.commit==L"😀");
  CHECK(enter("nihao[") && r.commit==L"你");
  CHECK(enter("nihao]") && r.commit==L"好");
  CHECK(enter("nihao\xa2\r") && r.commit==L"ni");
  CHECK(enter("nihao\xa0" "a\r") && r.commit==L"niahao");
  CHECK(enter("nihaop\b\r") && r.commit == L"nihao");
  CHECK(enter("hanyu\x1b") && r.commit.empty() && !engine.composing());
  CHECK(enter("ceshi,") && !r.commit.empty() && r.commit.back() == L'，');
  CHECK(enter("zhong"));
  engine.reset();
  CHECK(!engine.composing() && enter("guo\r") && r.commit == L"guo");
  CHECK(enter("woxiangshishizhegeshurufa ") && r.commit.size() >= 8 &&
        !engine.composing());
  // 跨两个窗口后回删，原文、候选与提交边界必须仍属于完整输入。
  const std::string phrase =
      "jintianwanshangyiqiquchifanranhouwomenzaiqugongyuansanbukanfengjing";
  CHECK(enter(phrase) && engine.composing() && r.commit.empty());
  CHECK(enter(std::string(phrase.size() - 5, '\b')) && enter("\r"));
  CHECK(r.commit == L"jinti" && !engine.composing());
  CHECK(enter(phrase) && !r.candidates.empty());
  auto first = r.candidates.substr(0, r.candidates.find(L'\n'));
  CHECK(first.size() > 3 && enter(" ") && r.commit == first.substr(3));
  CHECK(!engine.composing());
  engine.close();
  CHECK(!engine.send('a', r));
  return 0;
}

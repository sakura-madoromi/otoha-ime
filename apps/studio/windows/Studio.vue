<script setup lang="ts">
/** Windows 离线设置。界面复用 Studio，桥接层只传结构化选项。 */
import { computed, ref } from "vue";
import { Moon, PanelLeftClose, PanelLeftOpen, Sun, Trash2 } from "lucide-vue-next";
import AppSidebar from "../src/components/layout/AppSidebar.vue";
import AppearanceSection from "../src/components/preferences/AppearanceSection.vue";
import DecodingContextSection from "../src/components/preferences/DecodingContextSection.vue";
import FluentUiSection, { type FluentUiPalette, type FluentUiThemeMode } from "../src/components/preferences/FluentUiSection.vue";
import ClearLearningModal from "../src/components/ui/ClearLearningModal.vue";
import PageHeader from "../src/components/ui/PageHeader.vue";
import SettingsCard from "../src/components/ui/SettingsCard.vue";
import SettingsGroup from "../src/components/ui/SettingsGroup.vue";
import ToggleSwitch from "../src/components/ui/ToggleSwitch.vue";
import InputSchemesView from "../src/views/InputSchemesView.vue";
import ModelsView from "../src/views/ModelsView.vue";
import ChunkMatrixSection from "../src/components/preferences/ChunkMatrixSection.vue";
import LexiconView from "../src/views/LexiconView.vue";
import { NAV_GROUPS, type NavTab } from "../src/composables/navigation";
import { useTheme } from "../src/composables/useTheme";
import type { DoublePinyinDef, LearnedEntry, ModelInfo, RuntimeConfig, RuntimeConfigPatch, SchemeMeta, UserPhrase } from "../src/types/runtime";

interface Preferences {
  advanced: Partial<RuntimeConfig>;
  typo: boolean; fuzzy: number; sentence_prefix: boolean;
  scheme: string; theme: string; auto_theme: boolean; font_size: number; reduced_motion: boolean;
  scale: number; width: number; brace: number; learn_words: boolean; remember_apps: boolean;
  no_windows: boolean; ascii_punct: boolean; phrases: UserPhrase[];
  tools_enabled: RuntimeConfig["tools_enabled"];
}
interface State {
  models: ModelInfo[];
  active_model_id: string;
  supports_dag: boolean;
  prefix_limit: number;
  prefs: Preferences;
  config: RuntimeConfig;
  keymap: DoublePinyinDef;
  schemes: SchemeMeta[];
}
interface Bridge {
  postMessage(data: object): void;
  addEventListener(name: "message", handler: (event: MessageEvent) => void): void;
}
const bridge = (window as unknown as { chrome: { webview: Bridge } }).chrome.webview;
const version = __APP_VERSION__;
const sizes = [
  { key: "scale", title: "整体缩放（%）", initial: 100, min: 75, max: 150, step: 5 },
  { key: "width", title: "最大宽度（逻辑像素）", initial: 800, min: 360, max: 1280, step: 40 },
] as const;
const groups = NAV_GROUPS.map(g => ({ ...g, items: g.items.filter(i =>
  ["models", "schemes", "lexicon", "preferences"].includes(i.id)) })).filter(g => g.items.length);
const tab = ref<NavTab>("lexicon");
const collapsed = ref(false);
const state = ref<State>();
const prefs = computed(() => state.value?.prefs);
const entries = ref<LearnedEntry[]>([]);
const query = ref("");
const words = computed(() => entries.value.filter(e => [e.word, e.pinyin_key].some(v => v.includes(query.value))));
const showClear = ref(false);
const saving = ref(false);
const message = ref("");
const { theme, toggleTheme } = useTheme();
const braces: RuntimeConfig["brace_punct_mode"][] = ["corner", "double_corner", "halfwidth"];

function send(op: string, data: object = {}) {
  if (saving.value) return;
  saving.value = true;
  bridge.postMessage({ op, ...data });
}
bridge.addEventListener("message", ({ data }) => {
  saving.value = false;
  if (data.error) {
    message.value = data.error;
    return;
  }
  if (Array.isArray(data)) entries.value = data;
  else if (data.prefs) {
    data.config.brace_punct_mode = braces[data.prefs.brace] ?? "corner";
    state.value = data;
  } else if (state.value) Object.assign(state.value, data);
  message.value = "";
});
send("read");

function save(patch: Partial<Preferences>) {
  send("save", { prefs: { ...prefs.value, ...patch } });
}
function patchConfig(patch: RuntimeConfigPatch | Partial<RuntimeConfig>) {
  const advanced = { ...prefs.value!.advanced, ...patch };
  if (patch.beam_prune_gap != null && patch.beam_prune_gap_auto == null) advanced.beam_prune_gap_auto = false;
  if (patch.second_sentence_margin != null && patch.second_sentence_margin_auto == null) advanced.second_sentence_margin_auto = false;
  const c = { ...state.value!.config, ...patch };
  send("save", { prefs: { ...prefs.value,
    scheme: c.input_scheme, no_abbr: !c.abbr_pinyin_enabled, advanced,
    fuzzy: state.value!.supports_dag ? c.fuzzy_pinyin_mask : prefs.value!.fuzzy,
    typo: state.value!.supports_dag ? c.typo_1edit_enabled : prefs.value!.typo, traditional: c.traditional_chinese,
    compact: c.double_pinyin_preedit_mode === "compact", page_size: c.candidate_page_size,
    comma_paging: c.comma_period_paging, no_brackets: !c.select_char_brackets,
    no_smart_number: !c.smart_number_punct, no_underline: !c.candidate_underline,
    no_auto_punct: !c.punct_auto_commit, punct_keys: c.punct_auto_commit_keys,
    brace: braces.indexOf(c.brace_punct_mode!), cycle_key: c.sentence_cycle_key,
  } });
}
const palette = computed(() => prefs.value?.theme.startsWith("sakura") ? "sakura" : "otoha");
const mode = computed(() => prefs.value?.auto_theme ? "auto" : prefs.value?.theme.endsWith("dark") ? "dark" : "light");
function fluent(p: { themeMode?: FluentUiThemeMode; palette?: FluentUiPalette; fontSize?: number; reducedMotion?: boolean }) {
  const m = p.themeMode ?? mode.value;
  save({
    theme: ((p.palette ?? palette.value) === "sakura" ? "sakura_" : "") + (m === "auto" ? theme.value : m),
    auto_theme: m === "auto", font_size: p.fontSize ?? prefs.value!.font_size,
    reduced_motion: p.reducedMotion ?? prefs.value!.reduced_motion,
  });
}
function switchTheme() {
  toggleTheme();
  if (prefs.value?.auto_theme) fluent({});
}
function refreshWords(q: string) {
  query.value = q;
  send("words");
}
function importPhrases(text: string, merge: boolean) {
  const added: UserPhrase[] = [];
  for (const line of text.trim().split(/\r?\n/)) {
    if (!line.trim() || /^[#;]/.test(line.trim())) continue;
    const rime = line.split("\t");
    const match = /^([^,=]+)(?:,(\d+))?=(.+)$/.exec(line);
    if (rime.length < 2 && !match) { message.value = "请检查短语导入格式"; return; }
    const [value, code, weight] = rime.length >= 2 ? rime :
      [match![3], match![1], String(100 - Math.min(99, Math.max(1, Number(match![2] ?? 1))))];
    added.push({ id: crypto.randomUUID(), code: code.trim().toLowerCase(), text: value.trim().replace(/\\\\/g, "\\"),
      weight: Number.isInteger(Number(weight)) ? Number(weight) : 100, enabled: true, scheme_filter: "all" });
  }
  if (added.length) save({ phrases: [...added, ...(merge ? prefs.value!.phrases : [])] });
}
</script>

<template>
  <div class="mica-shell flex h-screen w-screen overflow-hidden text-text">
    <AppSidebar :collapsed="collapsed" :active-tab="tab" :groups="groups" hide-runtime
      :has-updates-badge="false" online :saving="saving" :studio-version="version"
      :status="null" :config="state?.config ?? null" @select-tab="v => { tab = v; entries = [] }" />
    <div class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <header class="flex h-[52px] shrink-0 items-center justify-between gap-3 px-4">
        <button type="button" class="otoha-btn-ghost h-8 w-8 p-0 text-text-muted" :title="collapsed ? '展开侧栏' : '收起侧栏'" @click="collapsed = !collapsed">
          <PanelLeftOpen v-if="collapsed" class="h-4 w-4" /><PanelLeftClose v-else class="h-4 w-4" />
        </button>
        <span role="status" class="text-xs" :class="message ? 'text-primary' : 'text-text-muted'">
          {{ message || (saving ? "正在读取或保存…" : "修改自动保存，下一次组句生效") }}
        </span>
        <button type="button" :disabled="saving" class="otoha-btn-ghost h-8 w-8 p-0" title="切换主题" @click="switchTheme">
          <Sun v-if="theme === 'dark'" class="h-4 w-4" /><Moon v-else class="h-4 w-4" />
        </button>
      </header>
      <main v-if="state && prefs" :key="tab" class="flex-1 overflow-y-auto rounded-tl-[10px] border-t border-l border-border bg-bg-page px-7 py-6 lg:px-9 lg:py-7">
        <div class="mx-auto max-w-[1160px] space-y-5">
          <LexiconView v-if="tab === 'lexicon'" standalone online :saving="saving" :config="state.config"
            :lexicon="null" :phrases="prefs.phrases" :learned-entries="words" :learned-total="words.length"
            :learned-privacy-blocked="false" :loading-learned="saving"
            @update-tools="v => save({ tools_enabled: v })" @save-phrases="v => save({ phrases: v })"
            @import-phrases="importPhrases" @notify="v => message = v" @refresh-learned="refreshWords"
            @forget-learned="(key, word) => send('forget', { key, word })" @clear-learning="send('clear')" />
          <ModelsView v-else-if="tab === 'models'" standalone online :config="state.config"
            :runtime-version="version" :models="state.models" :active-model-id="state.active_model_id"
            :model-ready="!!state.active_model_id" :sae-patches="[]" :loading-sae-patches="false"
            :lexicon-packs="[]" :rule-packs="[]" :loading-packs="false"
            :updater-state="null" :update-progress="null" :saving="saving" :loading="saving"
            @refresh="send('read')" @switch-model="id => send('switch', { id })"
            @import-model="source => send('import', { source })" @patch-config="patchConfig" />
          <InputSchemesView v-else-if="tab === 'schemes'" online :saving="saving" :config="state.config"
            :schemes="state.schemes" :custom-keymap="state.keymap" :supports-dag="state.supports_dag"
            @select-scheme="scheme => save({ scheme })" @patch-config="patchConfig"
            @toggle-abbr-pinyin="v => patchConfig({ abbr_pinyin_enabled: v })"
            @save-custom-keymap="keymap => send('keymap', { keymap })" />
          <template v-else>
            <PageHeader title="手感与隐私" description="设置只保存在本机。已打开的应用可能需要重新启动。" />
            <AppearanceSection online :saving="saving" :config="state.config" @patch-config="patchConfig" />
            <FluentUiSection standalone enabled :saving="saving" :theme-mode="mode" :palette="palette"
              :font-size="prefs.font_size || 17.5" :reduced-motion="prefs.reduced_motion" @update="fluent" />
            <SettingsGroup title="Windows 候选窗与输入">
              <SettingsCard v-for="v in sizes" :key="v.key" :title="v.title">
                <template #action>
                  <div class="flex w-52 items-center gap-3">
                    <input class="otoha-range flex-1" type="range" :aria-label="v.title" :min="v.min" :max="v.max" :step="v.step"
                      :value="prefs[v.key] || v.initial" :disabled="saving"
                      @change="save({ [v.key]: Number(($event.target as HTMLInputElement).value) })" />
                    <span class="mono-num w-14 text-right text-xs font-semibold">{{ prefs[v.key] || v.initial }}</span>
                  </div>
                </template>
              </SettingsCard>
              <SettingsCard title="全拼长句分窗">
                <template #action><ToggleSwitch label="全拼长句分窗" :model-value="!prefs.no_windows" :disabled="saving" @update:model-value="v => save({ no_windows: !v })" /></template>
              </SettingsCard>
              <SettingsCard title="默认使用英文标点">
                <template #action><ToggleSwitch label="默认使用英文标点" :model-value="prefs.ascii_punct" :disabled="saving" @update:model-value="v => save({ ascii_punct: v })" /></template>
              </SettingsCard>
            </SettingsGroup>
            <SettingsGroup title="隐私模式与习惯学习">
              <SettingsCard title="当前句前文消歧"
                :description="state.prefix_limit ? '仅在普通输入框开始组句时读取光标前最多 ' + state.prefix_limit + ' 个字符，遇换行或句末标点截断。仅本地推理，不保存前文。' : '当前模型不支持前文消歧，切换到支持的模型后可用。'">
                <template #action>
                  <ToggleSwitch label="当前句前文消歧" :model-value="!!state.prefix_limit && prefs.sentence_prefix"
                    :disabled="saving || !state.prefix_limit" @update:model-value="v => save({ sentence_prefix: v })" />
                </template>
              </SettingsCard>
              <SettingsCard title="本地用户输入习惯学习" description="只记住主动选择的 2 至 6 字短词、拼音和次数。使用当前 Windows 账户加密，不保存光标前文。">
                <template #action><ToggleSwitch label="本地用户输入习惯学习" :model-value="prefs.learn_words" :disabled="saving" @update:model-value="v => save({ learn_words: v })" /></template>
              </SettingsCard>
              <SettingsCard title="按应用自动记忆初始中英文" description="同名程序共用 Shift 切换偏好，不保存窗口标题或网页。">
                <template #action><ToggleSwitch label="按应用自动记忆初始中英文" :model-value="prefs.remember_apps" :disabled="saving" @update:model-value="v => save({ remember_apps: v })" /></template>
              </SettingsCard>
              <SettingsCard title="清除全部个人学习记录" :icon="Trash2">
                <template #action><button class="otoha-btn-secondary px-3 py-1.5 text-xs" :disabled="saving" @click="showClear = true">清除记录</button></template>
              </SettingsCard>
              <ClearLearningModal standalone online :open="showClear" :saving="saving" @close="showClear = false" @confirm="send('clear')" />
            </SettingsGroup>
            <ChunkMatrixSection online :saving="saving" :config="state.config" @patch-config="patchConfig" />
            <DecodingContextSection standalone online :saving="saving" :config="state.config" @patch-config="patchConfig" />
          </template>
        </div>
      </main>
    </div>
  </div>
</template>

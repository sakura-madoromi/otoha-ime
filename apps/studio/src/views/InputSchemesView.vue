<script setup lang="ts">
/** 输入方案页：CLI Proxy API 独立卡片网格 + Magpie 风格选项卡片 + 圆润双拼键位图谱。 */
import { computed, ref, watch } from "vue";
import { AudioLines, Check, Keyboard, Pencil, Sparkles } from "lucide-vue-next";
import DoublePinyinKeyboard from "../components/schemes/DoublePinyinKeyboard.vue";
import CustomKeymapModal from "../components/schemes/CustomKeymapModal.vue";
import DisclosureSection from "../components/ui/DisclosureSection.vue";
import PageHeader from "../components/ui/PageHeader.vue";
import SettingsCard from "../components/ui/SettingsCard.vue";
import StatusBadge from "../components/ui/StatusBadge.vue";
import ToggleSwitch from "../components/ui/ToggleSwitch.vue";
import type {
  DoublePinyinDef,
  RuntimeConfig,
  RuntimeConfigPatch,
  SchemeMeta,
} from "../types/runtime";

interface FuzzyPairDef {
  bit: number;
  label: string;
  example: string;
}

const INITIAL_FUZZY_PAIRS: FuzzyPairDef[] = [
  { bit: 0, label: "z / zh", example: "总 / 中" },
  { bit: 1, label: "c / ch", example: "次 / 吃" },
  { bit: 2, label: "s / sh", example: "思 / 是" },
  { bit: 3, label: "l / n", example: "蓝 / 男" },
  { bit: 4, label: "f / h", example: "发 / 花" },
  { bit: 5, label: "r / l", example: "热 / 乐" },
];

const FINAL_FUZZY_PAIRS: FuzzyPairDef[] = [
  { bit: 6, label: "an / ang", example: "班 / 帮" },
  { bit: 7, label: "en / eng", example: "分 / 风" },
  { bit: 8, label: "in / ing", example: "心 / 星" },
  { bit: 9, label: "ian / iang", example: "先 / 香" },
  { bit: 10, label: "uan / uang", example: "关 / 光" },
];

const props = defineProps<{
  config: RuntimeConfig | null;
  schemes: SchemeMeta[];
  customKeymap: DoublePinyinDef | null;
  supportsDag?: boolean;
  saving: boolean;
  online: boolean;
}>();

const emit = defineEmits<{
  (e: "select-scheme", schemeId: string): void;
  (e: "toggle-abbr-pinyin", enabled: boolean): void;
  (e: "patch-config", patch: RuntimeConfigPatch): void;
  (e: "open-custom-editor"): void;
  (e: "save-custom-keymap", keymap: DoublePinyinDef): void;
}>();

const previewId = ref<string>("full_pinyin");
const customModalOpen = ref(false);

watch(
  () => props.config?.input_scheme,
  (active) => {
    if (active) previewId.value = active;
  },
  { immediate: true },
);

const previewScheme = computed<SchemeMeta | null>(() => {
  return (
    props.schemes.find((s) => s.id === previewId.value) ??
    props.schemes.find((s) => s.id === props.config?.input_scheme) ??
    props.schemes[0] ??
    null
  );
});

const isFullPinyin = computed(() => (props.config?.input_scheme ?? "full_pinyin") === "full_pinyin");

const fuzzyMask = computed(() => (props.config?.fuzzy_pinyin_mask ?? 0) & 0x07ff);

const activeFuzzyCount = computed(() => {
  let m = fuzzyMask.value;
  let c = 0;
  while (m > 0) {
    c += m & 1;
    m >>= 1;
  }
  return c;
});

function isFuzzyBitOn(bit: number): boolean {
  return ((fuzzyMask.value >> bit) & 1) !== 0;
}

function toggleFuzzyBit(bit: number, enabled: boolean) {
  const next = enabled
    ? (fuzzyMask.value | (1 << bit)) & 0x07ff
    : fuzzyMask.value & ~(1 << bit) & 0x07ff;
  emit("patch-config", { fuzzy_pinyin_mask: next });
}

function clearAllFuzzy() {
  if (fuzzyMask.value === 0) return;
  emit("patch-config", { fuzzy_pinyin_mask: 0 });
}

function handleCellClick(sc: SchemeMeta) {
  previewId.value = sc.id;
  if (!props.online || props.saving) return;
  if (props.config?.input_scheme !== sc.id) {
    emit("select-scheme", sc.id);
  }
}

function openCustomModal() {
  emit("open-custom-editor");
  customModalOpen.value = true;
}

function handleSaveCustom(def: DoublePinyinDef) {
  emit("save-custom-keymap", def);
  customModalOpen.value = false;
}
</script>

<template>
  <div class="space-y-5">
    <PageHeader
      title="输入方案"
      description="单击方案卡片即可即时生效，支持全拼、7 套主流双拼与自定义键位"
    >
      <template #actions>
        <button
          type="button"
          :disabled="!online"
          class="otoha-btn-secondary px-3 py-1.5 text-xs"
          @click="openCustomModal"
        >
          <Pencil class="h-3.5 w-3.5" />
          自定义双拼键位
        </button>
      </template>
    </PageHeader>

    <!-- 离线空状态 -->
    <div
      v-if="schemes.length === 0"
      class="panel-surface px-6 py-12 text-center text-xs text-text-muted"
    >
      {{ online ? "正在读取可用输入方案…" : "本地推理服务离线，启动服务后可切换全拼与双拼方案" }}
    </div>

    <!-- 9 套输入方案独立卡片网格 -->
    <div v-else class="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
      <div
        v-for="sc in schemes"
        :key="sc.id"
        role="button"
        tabindex="0"
        class="panel-interactive flex flex-col justify-between p-4 text-left"
        :class="[
          config?.input_scheme === sc.id
            ? 'border-primary/50 bg-primary-bg/55'
            : '',
          !online ? 'cursor-not-allowed opacity-55' : 'cursor-pointer',
        ]"
        @click="handleCellClick(sc)"
        @keydown.enter.prevent="handleCellClick(sc)"
        @keydown.space.prevent="handleCellClick(sc)"
      >
        <div class="flex items-center justify-between gap-2">
          <span
            class="truncate text-[13.5px] font-semibold"
            :class="config?.input_scheme === sc.id ? 'text-primary' : 'text-text'"
          >
            {{ sc.name }}
          </span>
          <div class="flex shrink-0 items-center gap-1.5">
            <StatusBadge
              v-if="sc.uses_semicolon"
              tone="warning"
              title="该方案使用分号键参与编码"
            >
              含 ; 键
            </StatusBadge>
            <span
              v-if="config?.input_scheme === sc.id"
              class="flex h-5 w-5 items-center justify-center rounded-full bg-primary text-text-on-color"
            >
              <Check class="h-3 w-3" />
            </span>
          </div>
        </div>

        <p
          class="mt-1.5 line-clamp-2 text-xs leading-relaxed text-text-muted"
          :title="sc.description.replace(/`/g, '')"
        >
          {{ sc.description.replace(/`/g, "") }}
        </p>

        <div v-if="sc.id === 'custom'" class="mt-2.5">
          <button
            type="button"
            :disabled="!online || saving"
            class="text-xs font-medium text-primary hover:underline disabled:opacity-45"
            @click.stop="openCustomModal"
          >
            编辑键位映射
          </button>
        </div>
      </div>
    </div>

    <!-- 仅在选中双拼方案时展示键位图谱 -->
    <DoublePinyinKeyboard
      v-if="previewScheme && previewScheme.kind !== 'full_pinyin'"
      :scheme="previewScheme"
    />

    <!-- 仅在全拼模式下展示全拼简码与混拼开关 -->
    <SettingsCard
      v-if="config && isFullPinyin"
      title="全拼简码与简全混拼"
      :icon="Keyboard"
    >
      <template #description>
        允许用声母简拼与完整音节混输整句（例如输入 <code class="font-mono text-text-secondary">wshizgr</code> 输出「我是中国人」）
      </template>
      <template #action>
        <ToggleSwitch
          :model-value="config.abbr_pinyin_enabled ?? true"
          :disabled="!online || saving"
          label="全拼简码与简全混拼"
          @update:model-value="(v) => emit('toggle-abbr-pinyin', v)"
        />
      </template>
    </SettingsCard>

    <!-- V2.1 专属：全拼邻键 1-edit 纠错（仅全拼显示，切回 V2 模型时置灰提示） -->
    <SettingsCard
      v-if="config && isFullPinyin"
      title="全拼邻键 1-edit 纠错"
      :icon="Sparkles"
      :class="!supportsDag ? 'opacity-65' : ''"
    >
      <template #description>
        <span class="inline-flex flex-wrap items-center gap-2">
          <span>自动容忍全拼中的单键误触、漏键或相邻换位（如 <code class="font-mono text-text-secondary">zhonngguo</code> →「中国」），双拼下自动禁用</span>
          <StatusBadge v-if="!supportsDag" tone="neutral">需 V2.1 模型</StatusBadge>
        </span>
      </template>
      <template #action>
        <ToggleSwitch
          :model-value="config.typo_1edit_enabled ?? false"
          :disabled="!online || saving || !supportsDag"
          label="全拼邻键 1-edit 纠错"
          @update:model-value="(v) => emit('patch-config', { typo_1edit_enabled: v })"
        />
      </template>
    </SettingsCard>

    <!-- V2.1 专属：11 组模糊音设置（全拼与双拼共用，Magpie 渐进披露折叠区） -->
    <DisclosureSection
      v-if="config"
      title="模糊音设置（11 组）"
      :summary="
        activeFuzzyCount > 0
          ? `已开启 ${activeFuzzyCount} 组 · 全拼与双拼共用`
          : '已全部关闭 · 支持 6 组声母与 5 组前后鼻音模糊匹配'
      "
      :icon="AudioLines"
      :class="!supportsDag ? 'opacity-70' : ''"
    >
      <template #header-extra>
        <StatusBadge v-if="!supportsDag" tone="neutral">需 V2.1 模型</StatusBadge>
        <StatusBadge v-else-if="activeFuzzyCount > 0" tone="primary">
          已开 {{ activeFuzzyCount }}/11
        </StatusBadge>
      </template>

      <div class="space-y-4 px-5 py-4">
        <div
          v-if="!supportsDag"
          class="rounded-[6px] border border-border bg-bg-sunken px-3 py-2 text-xs text-text-muted"
        >
          当前激活模型不支持 V2.1 DAG 原生模糊音，切换至 Otoha V2.1 模型后以下配置自动生效。
        </div>

        <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
          <!-- 声母 6 组 -->
          <div class="space-y-1.5">
            <div class="text-[11.5px] font-semibold tracking-wide text-text-muted">
              声母模糊（6 组）
            </div>
            <div class="divide-y divide-border-subtle rounded-[6px] border border-border bg-bg-sunken/55">
              <div
                v-for="item in INITIAL_FUZZY_PAIRS"
                :key="item.bit"
                class="flex items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <div class="min-w-0">
                  <span class="font-mono text-[13px] font-semibold text-text">{{ item.label }}</span>
                  <span class="ml-2 text-xs text-text-muted">{{ item.example }}</span>
                </div>
                <ToggleSwitch
                  :model-value="isFuzzyBitOn(item.bit)"
                  :disabled="!online || saving || !supportsDag"
                  :label="`模糊音 ${item.label}`"
                  @update:model-value="(v) => toggleFuzzyBit(item.bit, v)"
                />
              </div>
            </div>
          </div>

          <!-- 韵母 5 组 -->
          <div class="space-y-1.5">
            <div class="text-[11.5px] font-semibold tracking-wide text-text-muted">
              韵母模糊（5 组）
            </div>
            <div class="divide-y divide-border-subtle rounded-[6px] border border-border bg-bg-sunken/55">
              <div
                v-for="item in FINAL_FUZZY_PAIRS"
                :key="item.bit"
                class="flex items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <div class="min-w-0">
                  <span class="font-mono text-[13px] font-semibold text-text">{{ item.label }}</span>
                  <span class="ml-2 text-xs text-text-muted">{{ item.example }}</span>
                </div>
                <ToggleSwitch
                  :model-value="isFuzzyBitOn(item.bit)"
                  :disabled="!online || saving || !supportsDag"
                  :label="`模糊音 ${item.label}`"
                  @update:model-value="(v) => toggleFuzzyBit(item.bit, v)"
                />
              </div>
            </div>
          </div>
        </div>

        <div v-if="activeFuzzyCount > 0" class="flex justify-end">
          <button
            type="button"
            :disabled="!online || saving || !supportsDag"
            class="otoha-btn-secondary px-3 py-1 text-xs"
            @click="clearAllFuzzy"
          >
            全部关闭
          </button>
        </div>
      </div>
    </DisclosureSection>

    <CustomKeymapModal
      :open="customModalOpen"
      :initial-keymap="customKeymap"
      :builtin-schemes="schemes"
      :saving="saving"
      @close="customModalOpen = false"
      @save="handleSaveCustom"
    />
  </div>
</template>

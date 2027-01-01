<script setup lang="ts">
/** 词组展开修订矩阵（锁左刷右）与自动断句加标点上屏预留设置分区（Magpie SettingsGroup + SettingsCard 风格）。 */
import { computed } from "vue";
import {
  Eye,
  Grid2x2,
  Keyboard,
  Lock,
  Sparkles,
} from "lucide-vue-next";
import SegmentedControl, { type SegmentOption } from "../ui/SegmentedControl.vue";
import SettingsCard from "../ui/SettingsCard.vue";
import SettingsGroup from "../ui/SettingsGroup.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import ToggleSwitch from "../ui/ToggleSwitch.vue";
import type {
  ChunkRepredictMode,
  RuntimeConfig,
  RuntimeConfigPatch,
} from "../../types/runtime";

const props = defineProps<{
  config: RuntimeConfig;
  saving: boolean;
  online: boolean;
}>();

const emit = defineEmits<{
  (e: "patch-config", patch: RuntimeConfigPatch): void;
}>();

const TRIGGER_KEY_OPTIONS: SegmentOption<RuntimeConfig["chunk_grid_trigger_key"]>[] = [
  { value: "ctrl_down", label: "Ctrl + ↓" },
  { value: "tab", label: "Tab" },
  { value: "down", label: "↓" },
  { value: "shift_tab", label: "Shift + Tab" },
  { value: "off", label: "关闭" },
];

const REPREDICT_MODE_OPTIONS: SegmentOption<ChunkRepredictMode>[] = [
  { value: "lock_left_auto", label: "锁左刷右（自动重预测右侧）" },
  { value: "explicit", label: "仅静态替换（不自动重预测）" },
];

// TODO(auto-punct-v1): 待模型包携带 `components.punct_weights`（punct.safetensors）与 `auto_punct_v1` 能力后激活交互。
const AUTO_PUNCT_KEY_OPTIONS: SegmentOption<RuntimeConfig["auto_punct_commit_key"]>[] = [
  { value: "ctrl_enter", label: "Ctrl + Enter" },
  { value: "shift_space", label: "Shift + Space" },
  { value: "off", label: "关闭" },
];

const gridControlsDisabled = computed(
  () => !props.online || props.saving || !props.config.chunk_grid_enabled,
);

const triggerConflictsWithCycle = computed(
  () =>
    props.config.chunk_grid_enabled &&
    props.config.chunk_grid_trigger_key === "tab" &&
    props.config.sentence_cycle_key === "tab",
);

const autoPunctSupported = computed(() => Boolean(props.config.model_supports_auto_punct));

const autoPunctMasterDisabled = computed(
  () => !props.online || props.saving || !autoPunctSupported.value,
);

const autoPunctSubDisabled = computed(
  () => autoPunctMasterDisabled.value || !props.config.auto_punct_enabled,
);
</script>

<template>
  <div class="space-y-6">
    <!-- 词组展开修订矩阵 -->
    <SettingsGroup title="词组展开修订矩阵">
      <SettingsCard
        title="启用二维词组修订矩阵"
        description="组句态展开二维多粒度修订矩阵，方向键选择、Enter 锁左刷右重预测"
        :icon="Grid2x2"
      >
        <template #action>
          <ToggleSwitch
            :model-value="config.chunk_grid_enabled"
            :disabled="!online || saving"
            label="启用二维词组修订矩阵"
            @update:model-value="(v) => emit('patch-config', { chunk_grid_enabled: v })"
          />
        </template>
      </SettingsCard>

      <SettingsCard
        title="展开触发快捷键"
        description="在单行组句态按下此键展开矩阵（Esc 或 Ctrl + ↑ 收起回单行候选，Space 选定当前高亮词并整句上屏）"
        :icon="Keyboard"
        :class="!config.chunk_grid_enabled ? 'opacity-60' : ''"
      >
        <template #action>
          <SegmentedControl
            :model-value="config.chunk_grid_trigger_key"
            :options="TRIGGER_KEY_OPTIONS"
            :disabled="gridControlsDisabled"
            @update:model-value="(v) => emit('patch-config', { chunk_grid_trigger_key: v })"
          />
        </template>
        <template v-if="triggerConflictsWithCycle" #footer>
          <p class="text-[11.5px] text-warning">
            当前「整句备选轮换快捷键」也设为 Tab，建议修改其中一项以免按键冲突。
          </p>
        </template>
      </SettingsCard>

      <SettingsCard
        title="重预测策略"
        description="确认单元格后的约束解码方式；矩阵内仍可按 Shift + Enter 临时仅静态替换当前格"
        :icon="Lock"
        :class="!config.chunk_grid_enabled ? 'opacity-60' : ''"
      >
        <template #action>
          <SegmentedControl
            :model-value="config.chunk_repredict_mode"
            :options="REPREDICT_MODE_OPTIONS"
            :disabled="gridControlsDisabled"
            @update:model-value="(v) => emit('patch-config', { chunk_repredict_mode: v })"
          />
        </template>
      </SettingsCard>
    </SettingsGroup>

    <!-- TODO(auto-punct-v1): 自动断句加标点上屏预留卡片 -->
    <SettingsGroup title="自动断句加标点上屏">
      <template #actions>
        <StatusBadge v-if="autoPunctSupported" tone="signal" dot>
          当前模型已支持
        </StatusBadge>
        <StatusBadge v-else tone="neutral" dot>
          预留特性 · 待加载标点模型
        </StatusBadge>
      </template>

      <SettingsCard
        title="启用自动断句加标点上屏"
        :icon="Sparkles"
        :class="!autoPunctSupported ? 'opacity-65' : ''"
      >
        <template #description>
          <span v-if="autoPunctSupported">
            使用当前模型内置的标点预测头在整句上屏时自动断句并补全中文标点
          </span>
          <span v-else>
            当前活跃模型包尚未包含 <code class="font-mono text-text-secondary">punct.safetensors</code> 标点权重，加载具备 <code class="font-mono text-text-secondary">auto_punct_v1</code> 能力的模型后自动解锁
          </span>
        </template>
        <template #action>
          <ToggleSwitch
            :model-value="config.auto_punct_enabled"
            :disabled="autoPunctMasterDisabled"
            label="启用自动断句加标点上屏"
            @update:model-value="(v) => emit('patch-config', { auto_punct_enabled: v })"
          />
        </template>
      </SettingsCard>

      <SettingsCard
        title="标点上屏触发热键"
        description="默认使用 Ctrl + Enter 以避开 Fcitx5 全局全角切换常用的 Shift + Space；未开启时透传给当前应用"
        :icon="Keyboard"
        :class="!autoPunctSupported || !config.auto_punct_enabled ? 'opacity-60' : ''"
      >
        <template #action>
          <SegmentedControl
            :model-value="config.auto_punct_commit_key"
            :options="AUTO_PUNCT_KEY_OPTIONS"
            :disabled="autoPunctSubDisabled"
            @update:model-value="(v) => emit('patch-config', { auto_punct_commit_key: v })"
          />
        </template>
      </SettingsCard>

      <SettingsCard
        title="幽灵标点预览"
        description="自动标点激活时，在候选窗内以半透明窄体样式预显待补全标点位置"
        :icon="Eye"
        :class="!autoPunctSupported || !config.auto_punct_enabled ? 'opacity-60' : ''"
      >
        <template #action>
          <ToggleSwitch
            :model-value="config.auto_punct_ghost_preview"
            :disabled="autoPunctSubDisabled"
            label="幽灵标点预览"
            @update:model-value="(v) => emit('patch-config', { auto_punct_ghost_preview: v })"
          />
        </template>
      </SettingsCard>
    </SettingsGroup>
  </div>
</template>

<script setup lang="ts">
import { ChevronDown, TriangleAlert } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { openContextMenuAt } from "../../composables/useContextMenu";
import { useExtrasStore } from "../../stores/extras";
import { useSettingsStore } from "../../stores/settings";
import type { TerminalId } from "../../api/types";
import Btn from "../ui/Btn.vue";
import "../../styles/extras.css";
import { t } from "../../i18n";

/** 设置里的「终端」：「在终端中打开」用哪一个。 */
const ex = useExtrasStore();
const settings = useSettingsStore();
onMounted(() => void ex.loadTerminals(true));

const list = computed(() => ex.terminals);
const nameOf = (id: TerminalId | null) => list.value?.terminals.find((x) => x.id === id)?.name ?? "";
const defaultName = computed(() => nameOf(list.value?.default ?? null));
const chosen = computed(() => settings.terminalApp);
const label = computed(() => (chosen.value ? nameOf(chosen.value) || t("已选的终端") : defaultName.value ? t("系统默认（{name}）", { name: defaultName.value }) : t("系统默认")));
const missing = computed(() => {
  const id = chosen.value;
  if (!id || !list.value) return "";
  const found = list.value.terminals.find((x) => x.id === id);
  return found && !found.available ? found.name : "";
});
const none = computed(() => !!list.value && !list.value.terminals.some((x) => x.available));

function pick(e: MouseEvent) {
  const l = list.value;
  openContextMenuAt(e.currentTarget as HTMLElement, [
    { label: defaultName.value ? t("系统默认（{name}）", { name: defaultName.value }) : t("系统默认"), checked: !chosen.value, run: () => void ex.setTerminal(null) },
    ...(l?.terminals ?? []).map((x) => ({ label: x.name, sub: x.available ? undefined : t("没有安装"), checked: chosen.value === x.id, disabled: !x.available, run: () => void ex.setTerminal(x.id) })),
  ]);
}
</script>

<template>
  <section id="st-terminal" class="st-sec">
    <h2 class="st-h">{{ t("终端") }}<span class="set-hs">{{ t("「在终端中打开」用哪一个") }}</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("终端程序") }}</div>
          <div v-if="none" class="st-sub warn-t"><TriangleAlert class="ic" />{{ t("这台电脑上没有找到可用的终端") }}</div>
          <div v-else-if="missing" class="st-sub warn-t"><TriangleAlert class="ic" />{{ t("没有找到 {name}，现在改用{other}", { name: missing, other: defaultName || t("系统默认") }) }}</div>
          <div v-else-if="ex.terminalFellBack" class="st-sub">{{ t("没有找到 {name}，已改用{other}", { name: ex.terminalFellBack, other: label }) }}</div>
          <div v-else class="st-sub">{{ t("打开的是工作副本或文件所在的文件夹") }}</div>
        </div>
        <Btn variant="out" size="sm" class="st-btn-pick" :disabled="!list" @click="pick">{{ label }}<ChevronDown class="ic sm" /></Btn>
      </div>
    </div>
  </section>
</template>

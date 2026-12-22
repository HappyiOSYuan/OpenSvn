<script setup lang="ts">
import { t } from "../../i18n";
import { Check, SlidersHorizontal, SquareArrowOutUpRight } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { useDpStore } from "../../stores/diffplus";
import { useSettingsStore } from "../../stores/settings";
import Btn from "../ui/Btn.vue";
import "../../styles/diffplus.css";

/**
 * 差异头里的两个图标按钮：差异选项（忽略空白、忽略换行符、显示不可见字符）和「用外部工具打开」。
 * 外部工具按钮只在 `ext` 给出时出现（文本差异）。
 */
const props = defineProps<{
  /** Opens the diff in an external tool; absent: no external button. */
  ext?: { wcPath: string; file: string; rev?: number | null; revA?: number | null; revB?: "WORKING" | number | null } | null;
}>();
const settings = useSettingsStore();
const dp = useDpStore();
const router = useRouter();

const open = ref<"" | "opts" | "ext">("");
const root = ref<HTMLElement | null>(null);
const altered = computed(() => settings.diffAltered());

function close() {
  open.value = "";
}
function onDown(e: MouseEvent) {
  if (open.value && root.value && !root.value.contains(e.target as Node)) close();
}
function onEsc(e: KeyboardEvent) {
  if (open.value && e.key === "Escape") {
    e.stopPropagation();
    close();
  }
}
onMounted(() => {
  document.addEventListener("mousedown", onDown, true);
  document.addEventListener("keydown", onEsc, true);
  window.addEventListener("keydown", onShortcut);
  window.addEventListener("focus", onFocus);
  void dp.detect();
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDown, true);
  document.removeEventListener("keydown", onEsc, true);
  window.removeEventListener("keydown", onShortcut);
  window.removeEventListener("focus", onFocus);
});
function onFocus() {
  void dp.windowBack();
}

async function toggleOpts() {
  open.value = open.value === "opts" ? "" : "opts";
  if (open.value) {
    await nextTick();
    root.value?.querySelector<HTMLElement>(".dpo-item")?.focus();
  }
}
function onMenuKey(e: KeyboardEvent) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  e.preventDefault();
  const items = [...(root.value?.querySelectorAll<HTMLElement>(".dpo-item") ?? [])];
  const i = items.indexOf(document.activeElement as HTMLElement);
  items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
}

// ---- external tool ----
const toolName = computed(() => dp.diffName);
const extTitle = computed(() => (toolName.value ? t("用 {n} 打开（{platformKey}）", { n: toolName.value, platformKey: dp.platformKey }) : t("用外部工具打开")));
async function pressExt() {
  if (!props.ext) return;
  if (settings.extTools.diff_tool !== "none" && toolName.value) {
    close();
    await dp.openDiff(props.ext);
    return;
  }
  await dp.detect();
  open.value = open.value === "ext" ? "" : "ext";
}
async function pick(id: string) {
  if (!props.ext) return;
  close();
  await settings.setExtTools({ diff_tool: id });
  await dp.openDiff(props.ext);
}
function goSettings() {
  close();
  void router.push({ name: "settings", query: { section: "ext" } });
}
function onShortcut(e: KeyboardEvent) {
  if (!props.ext || !e.shiftKey || e.altKey || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "d") return;
  if (document.querySelector(".dlg-root")) return;
  e.preventDefault();
  void pressExt();
}
watch(() => props.ext?.file, close);
</script>

<template>
  <span ref="root" class="dpt-w">
    <span class="dpt-b">
      <Btn variant="out" size="sm" icon :class="['dpt-opt', { on: altered }]" :title="t('差异选项')" :aria-label="t('差异选项')" aria-haspopup="menu" :aria-expanded="open === 'opts'" @click="toggleOpts">
        <SlidersHorizontal class="ic" /><i v-if="altered" class="dpt-dot" aria-hidden="true" />
      </Btn>
    </span>
    <span v-if="ext" class="dpt-b">
      <Btn variant="out" size="sm" icon :title="extTitle" :aria-label="extTitle" aria-haspopup="true" @click="pressExt"><SquareArrowOutUpRight class="ic" /></Btn>
    </span>

    <Transition name="pop">
      <div v-if="open === 'opts'" class="menu-pop dpo" role="menu" :aria-label="t('差异选项')" @keydown="onMenuKey">
        <div class="m-h">{{ t('比较时') }}</div>
        <button type="button" class="side-menu-item dpo-item" role="menuitemcheckbox" :aria-checked="settings.diffOptions.ignore_space" @click="settings.setDiffOptions({ ignore_space: !settings.diffOptions.ignore_space })">
          <span class="dpo-cb"><Check v-if="settings.diffOptions.ignore_space" class="ic xs" /></span>
          <span class="m-t">{{ t('忽略空白差异') }}<span class="m-s">{{ t('缩进、行尾空格不算改动') }}</span></span><span class="dpo-r mono">-x -w</span>
        </button>
        <button type="button" class="side-menu-item dpo-item" role="menuitemcheckbox" :aria-checked="settings.diffOptions.ignore_eol" @click="settings.setDiffOptions({ ignore_eol: !settings.diffOptions.ignore_eol })">
          <span class="dpo-cb"><Check v-if="settings.diffOptions.ignore_eol" class="ic xs" /></span>
          <span class="m-t">{{ t('忽略换行符差异') }}<span class="m-s">{{ t('CRLF 和 LF 不算改动') }}</span></span><span class="dpo-r mono">--ignore-eol-style</span>
        </button>
        <div class="m-sep" />
        <div class="m-h">{{ t('显示') }}</div>
        <button type="button" class="side-menu-item dpo-item" role="menuitemcheckbox" :aria-checked="settings.showInvisible" @click="settings.setShowInvisible(!settings.showInvisible)">
          <span class="dpo-cb"><Check v-if="settings.showInvisible" class="ic xs" /></span>
          <span class="m-t">{{ t('显示不可见字符') }}<span class="m-s">{{ t('空格、Tab 和行尾') }}</span></span>
        </button>
        <div v-if="settings.showInvisible" class="dpo-legend mono" aria-hidden="true"><span>{{ t('· 空格') }}</span><span>→ Tab</span><span>↵ LF</span><span>␍↵ CRLF</span></div>
        <div class="dpo-foot">{{ t('对所有差异都生效，下次打开还在。只影响显示，提交的内容不变。') }}</div>
      </div>

      <div v-else-if="open === 'ext'" class="menu-pop dpx" role="dialog" :aria-label="t('外部比较工具')">
        <template v-if="dp.found.length">
          <div class="dpx-h"><b>{{ t('还没有选外部比较工具') }}</b><span>{{ t('这台电脑上找到了 {n} 个，选一个以后这里就能一键打开。', { n: dp.found.length }) }}</span></div>
          <button v-for="t in dp.found" :key="t.id" type="button" class="side-menu-item" @click="pick(t.id)"><SquareArrowOutUpRight class="ic" /><span class="m-t">{{ t.name }}</span></button>
        </template>
        <template v-else>
          <div class="dpx-h"><b>{{ t('没有找到支持的比较工具') }}</b><span>{{ t('支持 Kaleidoscope、FileMerge、Visual Studio Code、BBEdit、Beyond Compare、P4Merge，也可以填自定义命令。装好以后在设置里点「重新检测」。') }}</span></div>
        </template>
        <div class="m-sep" />
        <button type="button" class="dpx-link" @click="goSettings">{{ dp.found.length ? t("在设置里选，或者填自定义命令") : t("去设置") }}</button>
      </div>
    </Transition>
  </span>
</template>

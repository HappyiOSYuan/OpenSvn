<script setup lang="ts">
import { t } from "../../i18n";
import { SquareArrowOutUpRight } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { useDpStore } from "../../stores/diffplus";
import { useSettingsStore } from "../../stores/settings";
import Btn from "../ui/Btn.vue";
import "../../styles/diffplus.css";

/** 冲突页头部的图标按钮：用外部工具做三方合并。还没选工具时弹出小弹层（只列支持三方合并的）。 */
const emit = defineEmits<{ start: [tool: string | null] }>();
const props = defineProps<{ disabled?: boolean }>();
const dp = useDpStore();
const settings = useSettingsStore();
const router = useRouter();
const root = ref<HTMLElement | null>(null);

onMounted(() => {
  void dp.detect();
  document.addEventListener("mousedown", onDown, true);
});
onBeforeUnmount(() => document.removeEventListener("mousedown", onDown, true));
function onDown(e: MouseEvent) {
  if (dp.mergePop && root.value && !root.value.contains(e.target as Node)) dp.mergePop = false;
}

const chosen = computed(() => dp.mergeId !== "none");
const no = computed(() => chosen.value && !dp.mergeCanDo);
const name = computed(() => dp.mergeName);
const noName = computed(() => {
  const id = dp.mergeId;
  return id === "custom" ? t("自定义命令") : (dp.toolById(id)?.name ?? t("这个工具"));
});
const mergers = computed(() => dp.found.filter((t) => t.can_merge));
const title = computed(() => (no.value ? t("{n} 不支持三方合并，在设置里另选一个", { n: noName.value }) : name.value ? t("用 {n} 解决（三方合并）", { n: name.value }) : t("用外部工具解决")));

function press() {
  if (props.disabled || no.value) return;
  if (name.value) emit("start", null);
  else dp.mergePop = !dp.mergePop;
}
async function pick(id: string) {
  dp.mergePop = false;
  await settings.setExtTools({ merge_tool: id });
  emit("start", id);
}
function goSettings() {
  dp.mergePop = false;
  void router.push({ name: "settings", query: { section: "ext" } });
}
</script>

<template>
  <span ref="root" class="dpt-w cfx-w">
    <Btn variant="out" size="sm" icon class="cfx-btn" :class="{ 'is-no': no }" :title="title" :aria-label="title" :aria-disabled="no || disabled ? 'true' : undefined" aria-haspopup="true" @click="press"><SquareArrowOutUpRight class="ic" /></Btn>
    <Transition name="pop">
      <div v-if="dp.mergePop" class="menu-pop dpx" role="dialog" :aria-label="t('外部合并工具')">
        <template v-if="mergers.length">
          <div class="dpx-h"><b>{{ t('还没有选解决冲突用的工具') }}</b><span>{{ t('这台电脑上找到了 {n} 个支持三方合并的，选一个以后这里就能一键打开。', { n: mergers.length }) }}</span></div>
          <button v-for="t in mergers" :key="t.id" type="button" class="side-menu-item" @click="pick(t.id)"><SquareArrowOutUpRight class="ic" /><span class="m-t">{{ t.name }}</span></button>
        </template>
        <div v-else class="dpx-h"><b>{{ t('没有找到支持三方合并的工具') }}</b><span>{{ t('支持 Kaleidoscope、FileMerge、Visual Studio Code、Beyond Compare、P4Merge，也可以填自定义命令。装好以后在设置里点「重新检测」。') }}</span></div>
        <div class="m-sep" />
        <button type="button" class="dpx-link" @click="goSettings">{{ t('在设置里选，或者填自定义命令') }}</button>
      </div>
    </Transition>
  </span>
</template>

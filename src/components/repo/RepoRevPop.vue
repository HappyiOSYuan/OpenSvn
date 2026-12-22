<script setup lang="ts">
import { t } from "../../i18n";
import { Check, History, Info, X } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref } from "vue";
import { runWithAuth } from "../../api/runWithAuth";
import { dialogOpen } from "../ui/dialogStack";
import { repoLog } from "../../api/svn";
import type { SvnLogEntry } from "../../api/types";
import { useRepoStore } from "../../stores/repo";
import { fmtWhen } from "../../utils/files";
import Btn from "../ui/Btn.vue";

/** 顶栏版本按钮和它的弹层：最新 / 输入版本号 / 这个目录最近的提交。选过去的版本后整窗褪色（pod.past）。 */
const repo = useRepoStore();
const btn = ref<HTMLElement | null>(null);
const open = ref(false);
const pos = ref({ x: 0, y: 0 });
const val = ref("");
const err = ref("");
const list = ref<SvnLogEntry[] | null>(null);
const loading = ref(false);

async function toggle() {
  if (open.value) return close();
  const r = btn.value?.getBoundingClientRect();
  if (!r) return;
  pos.value = { x: Math.max(12, Math.min(window.innerWidth - 372, r.right - 360)), y: r.bottom + 6 };
  open.value = true;
  val.value = "";
  err.value = "";
  list.value = null;
  window.addEventListener("pointerdown", away, true);
  window.addEventListener("keydown", key, true);
  await nextTick();
  document.querySelector<HTMLInputElement>(".rev-go input")?.focus();
  loading.value = true;
  try {
    list.value = await runWithAuth((c) => repoLog(repo.urlFor(repo.dir), { rev: repo.rev, limit: 8, credentials: c }));
  } catch {
    list.value = [];
  } finally {
    loading.value = false;
  }
}
function close() {
  open.value = false;
  window.removeEventListener("pointerdown", away, true);
  window.removeEventListener("keydown", key, true);
}
function away(e: PointerEvent) {
  const t = e.target as HTMLElement;
  if (!t.closest(".rev-pop") && !t.closest("[data-rev-btn]")) close();
}
function key(e: KeyboardEvent) {
  if (dialogOpen()) return;
  if (e.key === "Escape") (e.stopPropagation(), close());
}
onBeforeUnmount(close);

async function go(n: number | null) {
  const msg = await repo.setRev(n);
  if (msg) err.value = msg;
  else close();
}
function submit() {
  const m = val.value.trim().replace(/^r/i, "");
  if (!/^\d+$/.test(m)) {
    err.value = t("版本号是一个数字，例如 4700");
    return;
  }
  void go(Number(m));
}
</script>

<template>
  <span ref="btn" data-rev-btn>
    <Btn v-if="repo.past" variant="glass" class="rev-btn past" :on="open" :title="t('在看 r{rev}，点一下换版本', { rev: repo.rev ?? '' })" @click="toggle">
      <History class="ic" />
      <span class="mono">r{{ repo.rev }}</span><span class="m2">{{ repo.pastDay }}</span>
      <span class="x" role="button" tabindex="0" :aria-label="t('回到最新')" :title="t('回到最新')" @click.stop="repo.backToLatest()" @keydown.enter.stop.prevent="repo.backToLatest()"><X /></span>
    </Btn>
    <Btn v-else variant="glass" class="rev-btn" :on="open" :title="t('换一个版本看')" @click="toggle">
      <History class="ic" /><span>{{ t('最新') }}</span><span class="mono m2">{{ repo.head ? `r${repo.head}` : "" }}</span>
    </Btn>
  </span>
  <Teleport to="body">
    <Transition name="pop">
      <div v-if="open" class="rev-pop menu-pop" :style="{ left: `${pos.x}px`, top: `${pos.y}px` }" role="dialog" :aria-label="t('选择版本')">
        <button type="button" class="side-menu-item" @click="go(null)">
          <span class="r">{{ t('最新') }}</span>
          <span class="m-t"><span>{{ repo.head ? t("r{head}，跟着服务器走", { head: repo.head }) : t("跟着服务器走") }}</span></span>
          <Check v-if="!repo.past" class="m-ck" />
        </button>
        <div :class="['rev-go', { err: !!err }]">
          <span class="mono">r</span>
          <input v-model="val" type="text" inputmode="numeric" :placeholder="t('输入版本号')" :aria-label="t('版本号')" @keydown.enter.prevent="submit" @input="err = ''" />
          <Btn variant="ton" size="xs" @click="submit">{{ t('前往') }}</Btn>
        </div>
        <div v-if="err" class="rev-err">{{ err }}</div>
        <div class="m-sep" />
        <div class="m-h">{{ t('这个目录最近的提交') }}</div>
        <div v-if="loading" style="padding: 6px 10px; font-size: 12px; color: var(--ink-3)">{{ t('正在读取…') }}</div>
        <button v-for="l in list ?? []" :key="l.revision" type="button" class="side-menu-item" @click="go(l.revision)">
          <span class="r">r{{ l.revision }}</span>
          <span class="m-t"><span>{{ l.message.split("\n")[0] || t("（没有说明）") }}</span><small style="color: var(--ink-3); font-size: 11.5px">{{ l.author }}　{{ fmtWhen(l.date) }}</small></span>
          <Check v-if="repo.rev === l.revision" class="m-ck" />
        </button>
        <div class="rev-f"><Info />{{ t('只是看，不会改动服务器或任何工作副本。在过去的版本里可以检出、导出，或复制出分支。') }}</div>
      </div>
    </Transition>
  </Teleport>
</template>

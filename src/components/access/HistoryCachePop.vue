<script setup lang="ts">
import { computed } from "vue";
import { useAccessStore } from "../../stores/access";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { agoText, mb } from "../../utils/access";
import { Info } from "lucide-vue-next";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import { t } from "../../i18n";

/** 历史缓存弹层（handoff 5.2）：开关、说明、范围和占用、立即更新 / 清除 / 开始缓存 / 暂停。 */
const props = defineProps<{ path: string }>();
const access = useAccessStore();
const ws = useWorkspaceStore();
const wc = useWcStore();
const st = computed(() => access.cache[props.path]);
const name = computed(() => ws.list.find((w) => w.path === props.path)?.name ?? "");
const running = computed(() => !!access.cacheRunning[props.path]);
const prog = computed(() => access.cacheProgress[props.path]);
const has = computed(() => !!st.value && st.value.state !== "none" && st.value.revision_count > 0);
const head = computed(() => st.value?.head_rev || wc.snap(props.path)?.revision || ws.list.find((w) => w.path === props.path)?.revision || 0);
const pct = computed(() => (prog.value?.total ? Math.round((prog.value.done / prog.value.total) * 100) : null));
const on = computed(() => running.value || has.value);

function toggle() {
  if (running.value) void access.pauseCache(props.path);
  else if (st.value?.state === "complete") void access.clearCache(props.path);
  else void access.buildCache(props.path, "build", name.value);
}
</script>

<template>
  <div class="menu-pop ah-cp" role="dialog" :aria-label="t('历史缓存')">
    <div class="h"><b>{{ t("历史缓存") }}</b><button type="button" :class="['ah-sw', { on }]" role="switch" :aria-checked="on" :aria-label="t('历史缓存')" @click="toggle"><i /></button></div>
    <p>{{ t("把整段历史存到本机，搜索都在本机完成，不用等服务器。") }}</p>
    <div v-if="running" class="ah-cpr">
      <ProgressBar :value="pct" />
      <div class="l"><span>{{ t("已存 {done} / {total} 个版本", { done: prog?.done ?? st?.revision_count ?? 0, total: prog?.total || head || "…" }) }}</span><span class="muted">{{ t("已占用 {size}", { size: mb(st?.size_bytes ?? 0) }) }}</span></div>
      <div class="f"><Btn variant="out" size="sm" @click="access.pauseCache(path)">{{ t("暂停") }}</Btn></div>
    </div>
    <template v-else-if="has && st">
      <div class="kvs">
        <div class="kv"><span class="muted">{{ t("范围", { ctx: "cache" }) }}</span><span class="mono">{{ t("r1–r{rev}（{n} 个版本）", { rev: st.last_rev, n: st.revision_count }) }}</span></div>
        <div class="kv"><span class="muted">{{ t("占用") }}</span><span class="mono">{{ mb(st.size_bytes) }}</span></div>
        <div class="kv"><span class="muted">{{ t("更新") }}</span><span>{{ t("{when}；打开历史时自动补上新版本", { when: agoText(st.updated_at) || t("刚刚") }) }}</span></div>
      </div>
      <div class="f">
        <Btn variant="out" size="sm" @click="access.buildCache(path, st.state === 'complete' ? 'update' : 'build', name)">{{ st.state === "complete" ? t("立即更新") : t("接着缓存") }}</Btn>
        <Btn variant="red-soft" size="sm" @click="access.clearCache(path)">{{ t("清除") }}</Btn>
      </div>
    </template>
    <template v-else>
      <div class="kvs">
        <div class="kv"><span class="muted">{{ t("大小") }}</span><span>{{ head ? t("大约 {size}，{n} 个版本", { size: mb(Math.max(1, head) * 2200), n: head }) : t("大约 {size}", { size: mb(Math.max(1, head) * 2200) }) }}</span></div>
        <div class="kv"><span class="muted">{{ t("时间") }}</span><span>{{ t("第一次要下载几分钟，之后只补新版本") }}</span></div>
      </div>
      <div class="f"><Btn variant="primary" size="sm" @click="access.buildCache(path, 'build', name)">{{ t("开始缓存") }}</Btn></div>
    </template>
    <div class="fh"><Info class="ic sm" />{{ t("只存说明、作者、时间和改动的路径，不存文件内容。") }}</div>
  </div>
</template>

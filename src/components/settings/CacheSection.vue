<script setup lang="ts">
import { RefreshCw, Trash2 } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { useAccessStore } from "../../stores/access";
import { useSettingsStore } from "../../stores/settings";
import { useWorkspaceStore } from "../../stores/workspace";
import { agoText, mb } from "../../utils/access";
import Btn from "../ui/Btn.vue";

/** 设置里的「历史缓存」（handoff 5.5）：每个工作副本一行，开关 = 缓存 / 清除；占用、重建、全部清除。 */
const access = useAccessStore();
const ws = useWorkspaceStore();
const settings = useSettingsStore();

onMounted(async () => {
  await access.ensureListening();
  await Promise.all(ws.list.map((w) => access.loadCache(w.path)));
});
const hue = (path: string) => {
  const h = settings.hueOf(path);
  return { "--wh": String(h.h), "--wsc": String(h.sc) };
};
const st = (path: string) => access.cache[path];
const has = (path: string) => !!st(path) && st(path).state !== "none" && st(path).revision_count > 0;
const busy = (path: string) => !!access.cacheRunning[path];
const sub = (path: string) => {
  const s = st(path);
  const pr = access.cacheProgress[path];
  if (busy(path)) return `正在缓存，已存 ${pr?.done ?? s?.revision_count ?? 0} / ${pr?.total || s?.head_rev || "…"} 个版本`;
  if (!s || !has(path)) return "没有缓存，搜索历史时走服务器";
  const partial = s.state === "partial" ? "，没缓存完，点开关接着缓存" : "";
  return `r1–r${s.last_rev}，${s.revision_count} 个版本，${mb(s.size_bytes)}，更新于 ${agoText(s.updated_at) || "刚刚"}${partial}`;
};
const on = (path: string) => busy(path) || st(path)?.state === "complete" || st(path)?.state === "partial";
function toggle(path: string, name: string) {
  if (busy(path)) return void access.pauseCache(path);
  if (on(path) && st(path)?.state === "complete") void access.clearCache(path);
  else void access.buildCache(path, "build", name);
}
const total = computed(() => {
  const seen = new Set<string>();
  let n = 0;
  for (const w of ws.list) {
    const s = st(w.path);
    if (s && !seen.has(s.uuid)) {
      seen.add(s.uuid);
      n += s.size_bytes;
    }
  }
  return n;
});
const any = computed(() => ws.list.some((w) => has(w.path)));
</script>

<template>
  <section id="st-cache" class="st-sec">
    <h2 class="st-h">历史缓存<span class="set-hs">把整段历史存到本机，搜索不用等服务器</span></h2>
    <div class="st-card">
      <div v-if="!ws.list.length" class="st-row"><div class="st-sub">还没有工作副本</div></div>
      <div v-for="w in ws.list" :key="w.path" class="st-row">
        <div class="ah-cw">
          <div class="st-l"><i class="ah-wdot" :style="hue(w.path)" />{{ w.name }}</div>
          <div class="st-sub">{{ sub(w.path) }}</div>
        </div>
        <div class="ah-rb">
          <Btn v-if="has(w.path) && !busy(w.path)" variant="ghost" size="sm" icon title="重新缓存（删掉再全部取一遍）" aria-label="重建缓存" @click="access.buildCache(w.path, 'rebuild', w.name)"><RefreshCw class="ic" /></Btn>
          <Btn v-if="has(w.path) && !busy(w.path)" variant="ghost" size="sm" icon title="清除这个缓存" aria-label="清除缓存" @click="access.clearCache(w.path)"><Trash2 class="ic" /></Btn>
          <button type="button" :class="['ah-sw', { on: on(w.path) }]" role="switch" :aria-checked="on(w.path)" :aria-label="`${w.name} 的历史缓存`" @click="toggle(w.path, w.name)"><i /></button>
        </div>
      </div>
      <div class="st-row foot">
        <span class="st-sub st-snap-note">{{ any ? `共 ${mb(total)}，` : "" }}只存在这台电脑上；只存说明、作者、时间和改动的路径，不存文件内容</span>
        <Btn variant="red-soft" size="sm" :disabled="!any" @click="access.clearAllCaches(ws.list.map((w) => w.path))"><Trash2 class="ic sm" />全部清除</Btn>
      </div>
    </div>
  </section>
</template>

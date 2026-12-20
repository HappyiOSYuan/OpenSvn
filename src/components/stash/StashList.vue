<script setup lang="ts">
import { Layers, Package, PackageOpen, RefreshCw, Settings, Trash2 } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import type { StashFile, StashSummary } from "../../api/types";
import { useStashStore } from "../../stores/stash";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import SnapSkeleton from "../timemachine/SnapSkeleton.vue";
import Skeleton from "../ui/Skeleton.vue";
import DrawerTabs from "./DrawerTabs.vue";
import { dayLabel, fileNameOf, hm, sizeText } from "../timemachine/tmUtil";
import { statusBadge } from "./stashUtil";

/** 抽屉：贮藏列表（handoff 2.4）。卡片复用快照卡的外观。 */
const st = useStashStore();
const tm = useTmStore();
const router = useRouter();
const scroller = ref<HTMLElement | null>(null);

type FlatRow = { key: string; day: string; s: null } | { key: string; day: ""; s: StashSummary };
const flat = computed<FlatRow[]>(() => {
  const out: FlatRow[] = [];
  let last = "";
  for (const s of st.list) {
    const day = dayLabel(s.created_at);
    if (day !== last) {
      out.push({ key: `day:${day}`, day, s: null });
      last = day;
    }
    out.push({ key: s.id, day: "", s });
  }
  return out;
});
const collideN = (s: StashSummary) => (st.details[s.id]?.files ?? []).filter((f) => f.collides).length;
const names = (s: StashSummary) => s.paths.map(fileNameOf).join("，");
const detailOf = (s: StashSummary) => st.details[s.id] ?? null;
function fileMeta(f: StashFile): string {
  if (f.restore_action === "write_add") return "取回时重新加入";
  if (f.restore_action === "write_untracked") return "取回时放回";
  return f.node === "dir" ? "属性" : sizeText(f.size);
}
function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement;
  if (!t.classList.contains("snap-r")) return;
  const els = Array.from(scroller.value?.querySelectorAll<HTMLElement>(".snap-r") ?? []);
  const i = els.indexOf(t);
  const id = t.dataset.id ?? "";
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    els[Math.max(0, Math.min(els.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
  } else if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") {
    e.preventDefault();
    if (e.key !== "ArrowRight" || st.expanded !== id) void st.expand(id);
  } else if (e.key === "ArrowLeft" && st.expanded === id) {
    e.preventDefault();
    st.collapse();
  }
}
function toSettings() {
  tm.close();
  void router.push({ name: "settings", query: { section: "snapshots" } });
}
/** The first read of the stash list is still running. */
const loadingFirst = computed(() => (st.phase === "loading" || st.phase === "idle") && !st.list.length);
const none = computed(() => !st.canStashAny);
</script>

<template>
  <div class="tm-step">
    <DrawerTabs />
    <div class="st-act">
      <Btn variant="ton" :disabled="none" :title="none ? '没有可贮藏的改动' : undefined" @click="st.openDialog()"><Package />贮藏当前改动…</Btn>
    </div>
    <div ref="scroller" class="tm-scroll" @keydown="onKey">
      <template v-if="loadingFirst">
        <SnapSkeleton :rows="3" />
      </template>
      <div v-else-if="st.phase === 'error'" class="tm-empty q">
        <p>{{ st.loadError || "没能读取贮藏" }}</p>
        <Btn variant="out" size="sm" @click="st.reload()"><RefreshCw class="ic sm" />重试</Btn>
      </div>
      <div v-else-if="!st.list.length" class="tm-empty">
        <div class="tm-icbox"><Package /></div>
        <h4>还没有贮藏</h4>
        <p>手头的改动想先放一放、又不想提交时，把它们挪开：工作副本回到干净的样子，改动存在这台电脑上。之后随时拿回来。</p>
      </div>
      <TransitionGroup v-else name="snap" tag="div">
        <template v-for="r in flat" :key="r.key">
          <div v-if="!r.s" class="tm-day">{{ r.day }}</div>
          <div v-else :class="['snap', 'stash', { open: st.expanded === r.s.id }]" :data-snap="r.s.id">
            <div class="snap-r" role="button" tabindex="0" :data-id="r.s.id" :aria-expanded="st.expanded === r.s.id" @click="st.expand(r.s.id)">
              <span class="si"><Package /></span>
              <div class="tm-sb">
                <div class="t1"><span class="trunc">{{ r.s.name }}</span><span class="tm">{{ hm(r.s.created_at) }}</span></div>
                <div class="t2 trunc">{{ names(r.s) }}</div>
                <div class="t3">
                  <span><span class="wide">基于 r{{ r.s.base_rev }}，</span>{{ r.s.files_count }} 个文件，{{ sizeText(r.s.bytes) }}</span>
                  <span v-if="collideN(r.s)" class="tag mod sm">{{ collideN(r.s) }} 个文件需要你决定</span>
                  <span v-else-if="r.s.groups.length" class="tag neu sm"><Layers class="ic" />{{ r.s.groups[0] }}</span>
                </div>
              </div>
            </div>
            <div class="snap-x">
              <div>
                <template v-if="detailOf(r.s)">
                  <div v-if="collideN(r.s) === 1 && detailOf(r.s)!.files.find((f) => f.collides)" class="snap-warn">
                    {{ fileNameOf(detailOf(r.s)!.files.find((f) => f.collides)!.path) }} 贮藏之后又改过，取回时要选保留哪一份。
                  </div>
                  <div v-for="f in detailOf(r.s)!.files" :key="f.path" :class="['sf', { sel: st.expanded === r.s.id && st.pvFile === f.path }]" tabindex="0" :title="f.path" @click="st.selectFile(f.path)" @keydown.enter.prevent="st.selectFile(f.path)">
                    <span :class="['badge', statusBadge(f)[0]]">{{ statusBadge(f)[1] }}</span>
                    <span class="nm trunc">{{ fileNameOf(f.path) }}</span>
                    <span class="sf-m">
                      <span v-if="f.collides" class="lt">{{ f.collide_reason === "base_changed" ? "服务器上改过" : "现在也有改动" }}</span>
                      <span class="muted">{{ fileMeta(f) }}</span>
                    </span>
                  </div>
                  <div class="snap-f">
                    <Btn variant="ghost" size="xs" title="删除" @click="st.askDelete(r.s)"><Trash2 /><span class="wide">删除</span></Btn>
                    <span class="tm-sp" />
                    <Btn variant="out" size="xs" title="取回并保留贮藏" @click="st.getBack(r.s.id, true)">取回并保留<span class="wide">贮藏</span></Btn>
                    <Btn variant="primary" size="xs" title="取回并删除贮藏" @click="st.getBack(r.s.id, false)"><PackageOpen />取回并删除<span class="wide">贮藏</span></Btn>
                  </div>
                </template>
              </div>
            </div>
          </div>
        </template>
      </TransitionGroup>
    </div>
    <div class="tm-foot">
      <div class="tm-use-t st-foot">
        <span>贮藏共 <Skeleton v-if="loadingFirst" :w="44" :h="10" class="tm-sk-use" /><b v-else>{{ sizeText(st.bytes) }}</b></span>
        <span class="tm-keep wide">不会自动清理，删除后释放空间</span>
        <span class="tm-sp" />
        <Btn variant="ghost" size="xs" icon title="快照与贮藏设置" @click="toSettings"><Settings /></Btn>
      </div>
    </div>
  </div>
</template>

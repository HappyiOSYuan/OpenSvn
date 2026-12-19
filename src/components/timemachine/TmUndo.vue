<script setup lang="ts">
import { ArchiveRestore, ArrowDownToLine } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import { useTmStore } from "../../stores/timemachine";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { categoryOf } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import SnapNote from "./SnapNote.vue";
import TmHead from "./TmHead.vue";
import { badgeOf, fileNameOf, hm } from "./tmUtil";

/** 撤销更新确认（tm handoff 2.8）：说清楚会做哪两件事，初始焦点在「返回」，Enter 不会直接撤销。 */
const tm = useTmStore();
const wc = useWcStore();
const ws = useWorkspaceStore();
const root = ref<HTMLElement | null>(null);

const snap = computed(() => tm.current!);
const files = computed(() => tm.detail?.files ?? []);
const from = computed(() => snap.value.update?.from_rev ?? snap.value.base_rev);
const to = computed(() => snap.value.update?.to_rev ?? from.value);
const host = computed(() => {
  try {
    return new URL(ws.current?.url ?? "").host;
  } catch {
    return "服务器";
  }
});
const conflicts = computed(() => (wc.snap(ws.currentPath)?.items ?? []).filter((s) => categoryOf(s) === "conflict").length);
const range = computed(() => (to.value - from.value <= 1 ? `r${to.value}` : `r${from.value + 1} 至 r${to.value}`));

onMounted(async () => {
  await nextTick();
  root.value?.querySelector<HTMLElement>(".tm-back")?.focus();
});
</script>

<template>
  <div ref="root" class="tm-step">
    <TmHead :title="`撤销 ${hm(snap.created_at)} 的更新`" :sub="`更新前 r${from}，${snap.update?.local_changed ?? snap.files_count} 个文件有本地改动`" />
    <div class="tm-scroll tm-pad">
      <div class="tm-day">会做这两件事</div>
      <div class="rf plain">
        <div class="t"><ArrowDownToLine class="ic" />工作副本回到 r{{ from }}</div>
        <p>{{ hm(snap.created_at) }} 收到的 {{ range }} 会从工作副本里撤掉，服务器上的提交不受影响。</p>
      </div>
      <div class="rf plain">
        <div class="t"><ArchiveRestore class="ic" />写回更新前 {{ files.length }} 个文件的本地改动</div>
        <p>更新时 svn 合并过它们，写回后回到更新前的样子。</p>
        <div v-for="f in files" :key="f.path" class="rfl flush" :title="f.path"><span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span><span class="trunc">{{ fileNameOf(f.path) }}</span></div>
      </div>
      <div class="tm-notes">
        <SnapNote icon="info">需要连接服务器{{ host ? ` ${host}` : "" }}。更新之后你在其他文件里的改动会保留。</SnapNote>
        <SnapNote v-if="conflicts" kind="warn">有 {{ conflicts }} 个冲突还没解决，解决后才能撤销更新。</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn class="tm-back" variant="out" size="sm" @click="tm.back()">返回</Btn>
      <Btn variant="primary" size="sm" :disabled="conflicts > 0" @click="tm.doUndoUpdate()">撤销更新</Btn>
    </div>
  </div>
</template>

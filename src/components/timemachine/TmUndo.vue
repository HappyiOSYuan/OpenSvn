<script setup lang="ts">
import { ArchiveRestore, ArrowDownToLine, Clock, GitBranch } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import type { RestoreChoice } from "../../api/types";
import { useBranchStore } from "../../stores/branch";
import { useTmStore } from "../../stores/timemachine";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { categoryOf } from "../../utils/wc";
import { refOf } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import SnapNote from "./SnapNote.vue";
import TmHead from "./TmHead.vue";
import { badgeOf, fileNameOf, hm } from "./tmUtil";

/** 撤销更新确认（tm handoff 2.8）：说清楚会做哪两件事，初始焦点在「返回」，Enter 不会直接撤销。 */
const tm = useTmStore();
const wc = useWcStore();
const ws = useWorkspaceStore();
const br = useBranchStore();
const root = ref<HTMLElement | null>(null);
const isSwitch = computed(() => tm.current?.kind === "switch");
const fromRef = computed(() => refOf(snap.value.switch?.from_url ?? ""));
const toRef = computed(() => refOf(snap.value.switch?.to_url ?? ""));

const snap = computed(() => tm.current!);
const files = computed(() => tm.detail?.files ?? []);
/** 撤销切换：切换之后又改过的文件，每个选「保留当前」或「用快照覆盖」。 */
const later = computed(() => files.value.filter((f) => f.stored && f.changed_later));
const direct = computed(() => files.value.filter((f) => !(f.stored && f.changed_later)));
const options: { value: RestoreChoice; label: string }[] = [
  { value: "keep", label: "保留当前" },
  { value: "overwrite", label: "用快照覆盖" },
];
const writeCount = computed(() => direct.value.length + later.value.filter((f) => tm.choices[f.path] === "overwrite").length);
function undo() {
  const ch: Record<string, RestoreChoice> = {};
  for (const f of later.value) if (tm.choices[f.path] === "overwrite") ch[f.path] = "overwrite";
  void br.undoSwitch(snap.value.id, ch);
}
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
  for (const k of Object.keys(tm.choices)) delete tm.choices[k];
  for (const f of later.value) tm.choices[f.path] = "keep";
  await nextTick();
  root.value?.querySelector<HTMLElement>(later.value.length ? ".rf .seg button.on" : ".tm-back")?.focus();
});
</script>

<template>
  <div v-if="isSwitch" ref="root" class="tm-step">
    <TmHead :title="`撤销 ${hm(snap.created_at)} 的切换`" :sub="`从 ${fromRef.full} 切到 ${toRef.full}`" />
    <div class="tm-scroll tm-pad">
      <div class="tm-day">会做这两件事</div>
      <div class="rf plain">
        <div class="t"><GitBranch class="ic" />工作副本回到 {{ fromRef.full }} r{{ snap.switch?.from_rev ?? snap.base_rev }}</div>
        <p>用 svn switch 切回原来的位置，服务器上的内容不受影响。</p>
      </div>
      <div class="rf plain">
        <div v-if="direct.length" class="t"><ArchiveRestore class="ic" />写回切换前 {{ writeCount }} 个文件的本地改动</div>
        <div v-else class="t"><ArchiveRestore class="ic" />写回切换前的本地改动</div>
        <p v-if="direct.length">切换时存了这些文件的快照，写回后回到切换前的样子。</p>
        <p v-else>这些文件切换之后又改过，按下面的选择处理：保留当前，或用切换时的快照覆盖。</p>
        <div v-for="f in direct" :key="f.path" class="rfl flush" :title="f.path"><span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span><span class="trunc">{{ fileNameOf(f.path) }}</span></div>
      </div>
      <template v-if="later.length">
        <div class="tm-day">切换之后又改过（{{ later.length }}）</div>
        <div v-for="f in later" :key="f.path" class="rf">
          <div class="t">
            <span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span>
            <span class="trunc">{{ fileNameOf(f.path) }}</span>
            <span class="tag mod sm tm-ml"><Clock class="ic" />后来改过</span>
          </div>
          <p>
            {{ hm(snap.created_at) }} 切换后，{{ f.changed_at ? hm(f.changed_at) : "之后" }} 又改过这个文件<template v-if="f.current_stats">，现在相对基准 <span class="a-c">+{{ f.current_stats.added }}</span> <span class="d-c">−{{ f.current_stats.removed }}</span></template>。
          </p>
          <div class="rf-row">
            处理方式
            <Seg :options="options" :model-value="tm.choices[f.path] ?? 'keep'" @update:model-value="tm.choices[f.path] = $event" />
          </div>
          <SnapNote v-if="tm.choices[f.path] === 'overwrite'" class="rf-note">覆盖前会把当前内容另存为一条新快照。</SnapNote>
        </div>
      </template>
      <div class="tm-notes">
        <SnapNote icon="info">需要连接服务器{{ host ? ` ${host}` : "" }}。切换之后你在其他文件里的改动会保留。</SnapNote>
        <SnapNote v-if="conflicts" kind="warn">有 {{ conflicts }} 个冲突还没解决，解决后才能撤销切换。</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn class="tm-back" variant="out" size="sm" @click="tm.back()">返回</Btn>
      <Btn variant="primary" size="sm" :disabled="conflicts > 0" @click="undo">撤销切换</Btn>
    </div>
  </div>
  <div v-else ref="root" class="tm-step">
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

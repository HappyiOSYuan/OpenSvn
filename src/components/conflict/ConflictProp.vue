<script setup lang="ts">
import { Check, CircleAlert, CircleCheck, FileWarning, Folder, Pencil, RefreshCw, RotateCcw, X } from "lucide-vue-next";
import { computed } from "vue";
import { useConflictStore, type PropSel } from "../../stores/conflict";
import { segEllipsis } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";

const props = defineProps<{ path: string; file: string; name: string; dir: string; isDir: boolean }>();
const cf = useConflictStore();
const st = computed(() => cf.get(props.path, props.file)!);
const detail = computed(() => st.value.detail!);
const saving = computed(() => st.value.save === "saving");
const failed = computed(() => st.value.save === "failed");
const prej = computed(() => (props.isDir ? "dir_conflicts.prej" : `${props.name}.prej`));
const what = computed(() => (props.isDir ? "目录" : "文件"));
const title = computed(() => (props.isDir ? (props.file === "." ? "." : props.file) : props.name));
const names = computed(() => detail.value.props.map((p) => p.name));
const ready = computed(() => detail.value.props.length > 0 && detail.value.props.every((p) => st.value.props[p.name]?.pick != null));

const lines = (v: string | null) => (v == null ? [] : v.replace(/\n$/, "").split("\n"));
const count = (v: string | null) => (v == null ? "没有这个属性" : `${lines(v).length} 行`);
function added(side: string | null, base: string | null) {
  const b = new Set(lines(base));
  return (l: string) => !b.has(l) && side != null;
}

function pick(name: string, side: "mine" | "theirs" | "base") {
  if (saving.value) return;
  const p = detail.value.props.find((x) => x.name === name)!;
  const sel = st.value.props[name];
  sel.pick = side;
  sel.value = (side === "mine" ? p.mine : side === "theirs" ? p.theirs : p.base) ?? "";
}
function onInput(sel: PropSel, e: Event) {
  sel.value = (e.target as HTMLTextAreaElement).value;
  sel.pick = "manual";
}
function manual(name: string) {
  const sel = st.value.props[name];
  if (sel.pick == null) sel.pick = "manual";
  const el = document.getElementById(`cf-prop-${name}`) as HTMLTextAreaElement | null;
  sel.pick = "manual";
  el?.focus();
}
function reset() {
  for (const p of detail.value.props) st.value.props[p.name] = { pick: null, value: p.mine ?? "" };
}
function label(sel: PropSel) {
  return sel.pick === "mine" ? "用我的值" : sel.pick === "theirs" ? "用服务器的值" : sel.pick === "base" ? "回到原来的值" : sel.pick === "manual" ? "手动合并" : "尚未选择";
}
function save() {
  void cf.saveProps(props.path, props.file);
}
function reopen() {
  void cf.load(props.path, props.file, true);
}
function onKey(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (ready.value && !saving.value) save();
  }
}
const dirShort = computed(() => segEllipsis(props.dir, 48));
const textLines = (v: string) => Math.max(3, v.split("\n").length + 1);
</script>

<template>
  <div class="cf-panel cf-prop" tabindex="-1" @keydown="onKey">
    <div class="dhead">
      <StatusBadge kind="conflict" class="st-prop-badge" title="属性列 C" />
      <Folder v-if="isDir" class="ic sm tint-amber" />
      <span :class="['dh-name trunc', { mono: isDir }]">{{ title }}</span>
      <span v-if="!isDir && dir" class="dh-dir mono trunc" :title="file">{{ dirShort }}</span>
      <span v-for="n in names" :key="n" class="tag warn mono">{{ n }}</span>
      <span class="grow" />
      <span class="muted mono prej-src">冲突记录：{{ prej }}</span>
    </div>

    <div v-if="failed" class="inline-err" role="alert">
      <div class="inline-err-top">
        <div class="inline-err-l"><CircleAlert class="ic sm tint-red" /><span>标记已解决失败，属性冲突仍在，你选的属性值已保留</span></div>
        <div class="hunk-acts">
          <button v-if="st.stale" type="button" class="btn danger-soft xs" @click="reopen"><RotateCcw class="ic xs tint-red" />重新打开</button>
          <button v-else-if="ready" type="button" class="btn danger-soft xs" @click="save"><RotateCcw class="ic xs tint-red" />重试</button>
          <button type="button" class="banner-close err-x" aria-label="关闭" @click="st.save = 'idle'"><X class="ic sm tint-red" /></button>
        </div>
      </div>
      <pre class="inline-err-raw selectable">{{ st.saveError }}</pre>
    </div>

    <div :class="['prop-inline', { 'dim-lock': saving }]">
      <template v-for="p in detail.props" :key="p.name">
        <div class="prop-summary">
          <div class="prop-summary-l">
            <FileWarning class="ic sm tint-amber" />
            <span>{{ what }}属性 <b class="mono">{{ p.name }}</b> 在本地与服务器同时被修改，请选择采纳哪一份或手动合并属性值</span>
          </div>
          <span class="tag neutral">属性列 C</span>
        </div>
        <div class="prop-3grid">
          <div class="prop-card">
            <div class="prop-card-h base"><span>原来的值{{ detail.left_revision != null ? `（r${detail.left_revision}）` : "" }}</span><span class="muted prop-n">{{ count(p.base) }}</span></div>
            <div class="prop-lines selectable">
              <div v-for="(l, k) in lines(p.base)" :key="k" class="prop-ln">{{ l }}</div>
              <div v-if="p.base == null" class="prop-ln none">（原来没有这个属性）</div>
            </div>
          </div>
          <div class="prop-card">
            <div class="prop-card-h mine"><span>本地值（我的）</span><span class="muted prop-n">{{ count(p.mine) }}</span></div>
            <div class="prop-lines selectable">
              <div v-for="(l, k) in lines(p.mine)" :key="k" :class="['prop-ln', { 'add-mine': added(p.mine, p.base)(l) }]">{{ l }}</div>
              <div v-if="p.mine == null" class="prop-ln none">（本地已删除这个属性）</div>
            </div>
          </div>
          <div class="prop-card">
            <div class="prop-card-h theirs"><span>服务器改成的值{{ detail.right_revision != null ? `（r${detail.right_revision}）` : "" }}</span><span class="muted prop-n">{{ count(p.theirs) }}</span></div>
            <div class="prop-lines selectable">
              <div v-for="(l, k) in lines(p.theirs)" :key="k" :class="['prop-ln', { 'add-theirs': added(p.theirs, p.base)(l) }]">{{ l }}</div>
              <div v-if="p.theirs == null" class="prop-ln none">（服务器已删除这个属性）</div>
            </div>
          </div>
        </div>
        <div class="prop-result">
          <div class="prop-result-h">
            <span class="trunc">最终写入的 {{ p.name }} 属性值（{{ label(st.props[p.name]) }}，{{ lines(st.props[p.name].value).length }} 行）</span>
            <span class="hunk-acts">
              <button type="button" :class="['btn xs mine-soft', { active: st.props[p.name].pick === 'mine' }]" :disabled="saving" @click="pick(p.name, 'mine')">用我的值</button>
              <button type="button" :class="['btn xs theirs-soft', { active: st.props[p.name].pick === 'theirs' }]" :disabled="saving" @click="pick(p.name, 'theirs')">用服务器的值</button>
              <button type="button" :class="['btn xs base-soft', { active: st.props[p.name].pick === 'base' }]" :disabled="saving" @click="pick(p.name, 'base')">回到原来的值</button>
              <button type="button" :class="['btn xs', { active: st.props[p.name].pick === 'manual' }]" :disabled="saving" @click="manual(p.name)"><Pencil :class="['ic xs', { 'tint-blue': st.props[p.name].pick === 'manual' }]" />手动编辑</button>
            </span>
          </div>
          <textarea
            :id="`cf-prop-${p.name}`"
            class="prop-result-body selectable"
            :value="st.props[p.name].value"
            :rows="textLines(st.props[p.name].value)"
            :readonly="saving"
            spellcheck="false"
            wrap="off"
            :aria-label="`${p.name} 的最终属性值`"
            @input="onInput(st.props[p.name], $event)"
          />
        </div>
      </template>
    </div>

    <ProgressBar v-if="saving" />
    <div class="r-foot">
      <div class="r-foot-l">
        <RefreshCw v-if="saving" class="ic sm tint-blue spin" />
        <CircleAlert v-else-if="failed" class="ic sm tint-red" />
        <CircleCheck v-else-if="ready" class="ic sm tint-green" />
        <CircleAlert v-else class="ic sm tint-amber" />
        <span class="trunc">{{
          saving
            ? "正在写入属性值并执行标记已解决，请稍候…"
            : failed
              ? "上次保存失败，排查锁定或文件占用后可重试保存"
              : ready
                ? `保存后将更新${what}属性 ${names.join("、")}、标记已解决并清理 ${prej}`
                : "请先选择采纳哪一份属性值，或直接在下方编辑"
        }}</span>
      </div>
      <div class="r-foot-r">
        <Btn class="sm" :disabled="saving" dim @click="reset">重置</Btn>
        <Btn variant="primary" class="sm" :loading="saving" :disabled="!ready" dim title="保存并标记已解决（Cmd/Ctrl + S）" @click="save">
          <template v-if="saving">正在保存…</template>
          <template v-else-if="failed"><RotateCcw class="ic xs inv" />重试保存并标记已解决</template>
          <template v-else><Check class="ic xs inv" />保存并标记已解决</template>
        </Btn>
      </div>
    </div>
  </div>
</template>

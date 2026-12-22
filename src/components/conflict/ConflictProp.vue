<script setup lang="ts">
import { t, listText } from "../../i18n";
import { Check, Folder, RotateCcw, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useConflictStore, type PropSel } from "../../stores/conflict";
import { segEllipsis } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import CfFail from "./CfFail.vue";

const props = defineProps<{ path: string; file: string; name: string; dir: string; isDir: boolean }>();
const cf = useConflictStore();
const st = computed(() => cf.get(props.path, props.file)!);
const detail = computed(() => st.value.detail!);
const saving = computed(() => st.value.save === "saving");
const failed = computed(() => st.value.save === "failed");
const prej = computed(() => (props.isDir ? "dir_conflicts.prej" : `${props.name}.prej`));
const what = computed(() => (props.isDir ? t("目录") : t("文件")));
const title = computed(() => (props.isDir ? (props.file === "." ? "." : props.file) : props.name));
const names = computed(() => detail.value.props.map((p) => p.name));
const ready = computed(() => detail.value.props.length > 0 && detail.value.props.every((p) => st.value.props[p.name]?.pick != null));

const lines = (v: string | null) => (v == null ? [] : v.replace(/\n$/, "").split("\n"));
const count = (v: string | null) => (v == null ? t("没有这个属性") : t("{n} 行", { n: lines(v).length }));
/** 这一侧新增的行（相对原来的值）会高亮。 */
function isAdded(side: string | null, base: string | null, l: string) {
  return side != null && !new Set(lines(base)).has(l);
}

const OPTS = computed(
  () =>
    [
      ["mine", t("用我的值")],
      ["theirs", t("用服务器的值")],
      ["base", t("回到原来的值")],
      ["manual", t("手动编辑")],
    ] as const,
);

function pick(name: string, side: "mine" | "theirs" | "base" | "manual") {
  if (saving.value) return;
  const sel = st.value.props[name];
  if (side === "manual") {
    sel.pick = "manual";
    document.getElementById(`cf-prop-${name}`)?.focus();
    return;
  }
  const p = detail.value.props.find((x) => x.name === name)!;
  sel.pick = side;
  sel.value = (side === "mine" ? p.mine : side === "theirs" ? p.theirs : p.base) ?? "";
}
function onInput(sel: PropSel, e: Event) {
  sel.value = (e.target as HTMLTextAreaElement).value;
  sel.pick = "manual";
}
function reset() {
  for (const p of detail.value.props) st.value.props[p.name] = { pick: null, value: p.mine ?? "" };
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
const dirShort = computed(() => (props.dir ? `\u200E${segEllipsis(props.dir, 48)}\u200E` : ""));
const rows = (v: string) => Math.max(3, v.split("\n").length + 1);
</script>

<template>
  <div class="cf-fill cf-prop" tabindex="-1" @keydown="onKey">
    <div class="cf-dh">
      <span class="badge C" :aria-label="t('属性冲突')">C</span>
      <div class="cf-dt">
        <div class="fn"><Folder v-if="isDir" class="ic" /><span :class="['trunc', { mono: isDir }]">{{ title }}</span></div>
        <div v-if="!isDir && dir" class="fp trunc" :title="file">{{ dirShort }}</div>
      </div>
      <span v-for="n in names" :key="n" class="tag neu mono">{{ n }}</span>
      <span class="cf-dh-note">{{ t('冲突记录：{prej}', { prej }) }}</span>
    </div>

    <CfFail
      v-if="failed"
      :title="t('标记已解决失败，属性冲突仍在，你选的属性值已保留')"
      :raw="st.saveError"
      :stale="st.stale"
      :can-retry="ready"
      @retry="save"
      @reopen="reopen"
      @close="st.save = 'idle'"
    />

    <div :class="['cf-scroll', { locked: saving }]">
      <template v-for="p in detail.props" :key="p.name">
        <div class="note warn" style="margin: 0"><TriangleAlert class="ic" /><span>{{ t('{what}属性 {name} 在本地与服务器同时被修改，请选择采纳哪一份或手动合并属性值', { what, name: p.name }) }}</span></div>
        <div class="p3">
          <div class="p3c">
            <div class="p3h"><span>{{ detail.left_revision != null ? t("原来的值（r{rev}）", { rev: detail.left_revision }) : t("原来的值") }}</span><span class="muted">{{ count(p.base) }}</span></div>
            <div class="p3b">
              <div v-for="(l, k) in lines(p.base)" :key="k">{{ l }}</div>
              <div v-if="p.base == null" class="none">{{ t('（原来没有这个属性）') }}</div>
            </div>
          </div>
          <div class="p3c">
            <div class="p3h"><span>{{ t('本地值（我的）') }}</span><span class="muted">{{ count(p.mine) }}</span></div>
            <div class="p3b">
              <div v-for="(l, k) in lines(p.mine)" :key="k" :class="{ hi: isAdded(p.mine, p.base, l) }">{{ l }}</div>
              <div v-if="p.mine == null" class="none">{{ t('（本地已删除这个属性）') }}</div>
            </div>
          </div>
          <div class="p3c">
            <div class="p3h"><span>{{ detail.right_revision != null ? t("服务器改成的值（r{rev}）", { rev: detail.right_revision }) : t("服务器改成的值") }}</span><span class="muted">{{ count(p.theirs) }}</span></div>
            <div class="p3b">
              <div v-for="(l, k) in lines(p.theirs)" :key="k" :class="{ hi: isAdded(p.theirs, p.base, l) }">{{ l }}</div>
              <div v-if="p.theirs == null" class="none">{{ t('（服务器已删除这个属性）') }}</div>
            </div>
          </div>
        </div>
        <div class="cf-card pres">
          <div class="pres-h">
            <b>{{ t('最终写入的 {name} 属性值', { name: p.name }) }}</b>
            <span class="sp" />
            <Btn v-for="[v, l] in OPTS" :key="v" size="xs" :variant="st.props[p.name].pick === v ? 'ton' : 'out'" :disabled="saving" @click="pick(p.name, v)">{{ l }}</Btn>
          </div>
          <textarea
            :id="`cf-prop-${p.name}`"
            :class="['pres-b', { edit: st.props[p.name].pick === 'manual' }]"
            :value="st.props[p.name].value"
            :rows="rows(st.props[p.name].value)"
            :readonly="saving"
            :placeholder="st.props[p.name].pick == null ? t('选一个值，或点「手动编辑」逐行合并（每行一条规则）') : ''"
            spellcheck="false"
            wrap="off"
            :aria-label="t('{name} 的最终属性值', { name: p.name })"
            @input="onInput(st.props[p.name], $event)"
          />
        </div>
      </template>
      <div class="cf-foot">
        <span class="muted">{{ ready ? t("保存后将更新{what}属性 {names}、标记已解决并清理 {prej}", { what, names: listText(names), prej }) : t("先选择采纳哪一份属性值，或直接在上方编辑") }}</span>
        <Btn variant="out" :disabled="saving" @click="reset">{{ t('重置') }}</Btn>
        <Btn variant="primary" :loading="saving" :disabled="!ready" :title="t('保存并标记已解决（Cmd/Ctrl + S）')" @click="save">
          <template v-if="saving">{{ t('正在保存…') }}</template>
          <template v-else-if="failed"><RotateCcw class="ic" />{{ t('重试保存并标记已解决') }}</template>
          <template v-else><Check class="ic" />{{ t('保存并标记已解决') }}</template>
        </Btn>
      </div>
    </div>
  </div>
</template>

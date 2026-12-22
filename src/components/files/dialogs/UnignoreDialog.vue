<script setup lang="ts">
import { T } from "../../../i18n/T";
import { t, listText } from "../../../i18n";
import { Eye } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { svnPropDelete, toCommandError, wcItemDetail } from "../../../api/svn";
import { useFilesStore } from "../../../stores/files";
import { ancestorsOf, globMatch, nameOf, parentOf, rulesOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; path: string }>();
const files = useFilesStore();

type Source =
  | { kind: "exact"; dir: string; before: string; after: string }
  | { kind: "pattern"; dir: string; prop: "svn:ignore" | "svn:global-ignores"; pattern: string; value: string }
  | { kind: "client" };
const source = ref<Source | null>(null);
const busy = ref(false);
const error = ref("");
const name = computed(() => nameOf(props.path));
const dirLabel = (d: string) => (d === "" ? t("根目录", { ctx: "in" }) : t("{dir} 目录", { dir: d }));

onMounted(async () => {
  const nm = name.value;
  const dir = parentOf(props.path);
  try {
    const d = await wcItemDetail(props.wc, dir === "" ? "." : dir);
    const ign = d.props.find((p) => p.name === "svn:ignore")?.value ?? "";
    const rules = rulesOf(ign);
    if (rules.includes(nm)) {
      const left = rules.filter((r) => r !== nm);
      source.value = { kind: "exact", dir, before: rules.join("\n"), after: left.join("\n") };
      return;
    }
    const hit = rules.find((r) => globMatch(r, nm));
    if (hit) {
      source.value = { kind: "pattern", dir, prop: "svn:ignore", pattern: hit, value: ign };
      return;
    }
  } catch {
    /* fall through to the ancestors */
  }
  for (const a of [dir, ...ancestorsOf(props.path).reverse()].filter((x, i, arr) => arr.indexOf(x) === i)) {
    try {
      const d = await wcItemDetail(props.wc, a === "" ? "." : a);
      const g = d.props.find((p) => p.name === "svn:global-ignores")?.value ?? "";
      const hit = rulesOf(g).find((r) => globMatch(r, nm));
      if (hit) {
        source.value = { kind: "pattern", dir: a, prop: "svn:global-ignores", pattern: hit, value: g };
        return;
      }
    } catch {
      /* next one */
    }
  }
  source.value = { kind: "client" };
});

const patternWhere = computed(() => {
  const s = source.value;
  return s?.kind === "pattern" ? t("{dir}的 {prop}", { dir: dirLabel(s.dir), prop: s.prop }) : "";
});

async function unignoreExact() {
  busy.value = true;
  const p = props.path;
  const r = await files.doUnignore(props.wc, p);
  if (r.ok) files.closeDialog();
  else {
    busy.value = false;
    error.value = r.patterns?.length ? t("被通配规则 {rules} 忽略", { rules: listText(r.patterns) }) : t("没能取消忽略");
  }
}
async function dropRule() {
  const s = source.value;
  if (s?.kind !== "pattern") return;
  busy.value = true;
  const left = rulesOf(s.value).filter((r) => r !== s.pattern).join("\n");
  const err = left === "" ? null : await files.setProp(props.wc, s.dir, s.prop, left);
  if (left === "") {
    try {
      await svnPropDelete(props.wc, s.dir === "" ? "." : s.dir, s.prop);
      await files.afterOp(props.wc, [props.path]);
    } catch (e) {
      error.value = toCommandError(e).message;
      busy.value = false;
      return;
    }
  } else if (err) {
    error.value = err.message;
    busy.value = false;
    return;
  }
  files.closeDialog();
}
async function addOnly() {
  busy.value = true;
  files.closeDialog();
  await files.addOne(props.wc, props.path);
}
</script>

<template>
  <Dialog :open="true" :title="t('不再忽略 {name}', { name })" :icon="Eye" :width="520" :split="!!source && source.kind !== 'exact'" @close="files.closeDialog()">
    <template v-if="!source"><p class="dlg-desc" style="margin: 0">{{ t("正在查是哪条规则忽略了它…") }}</p></template>
    <template v-else-if="source.kind === 'exact'">
      <p class="dlg-desc" style="margin: 0">{{ t("从{dir}的 svn:ignore 里删掉规则 {name}。之后它会以「未跟踪」出现，提交{dir}的属性改动后对别人生效。", { dir: dirLabel(source.dir), name }) }}</p>
      <div class="pdiff">
        <div class="pcol"><div class="ph">{{ t("现在") }}</div><div class="pv"><div v-for="l in source.before.split('\n')" :key="l" :class="{ del: l === name }">{{ l }}</div></div></div>
        <div class="pcol"><div class="ph">{{ t("删除后") }}</div><div class="pv"><div v-for="l in source.after.split('\n').filter(Boolean)" :key="l">{{ l }}</div><div v-if="!source.after" class="none-t">{{ t("（没有规则）") }}</div></div></div>
      </div>
    </template>
    <template v-else-if="source.kind === 'pattern'">
      <p class="dlg-desc" style="margin: 0"><T k="它是被{where}里的 {pattern} 忽略的。" :params="{ where: patternWhere }"><template #pattern><span class="mono">{{ source.pattern }}</span></template></T>{{ source.prop === "svn:global-ignores" ? t('这条规则对{dir}以下所有层都生效。', { dir: dirLabel(source.dir) }) : "" }}</p>
      <div class="impact warn"><T v-if="source.prop === 'svn:global-ignores'" k="删掉这条规则后，所有目录里匹配 {pattern} 的项都会重新出现为未跟踪，不只这一个。只想要这一个文件，可以直接把它加入版本控制（加入的文件不受忽略规则影响）。" :params="{ dir: dirLabel(source.dir) }"><template #pattern><span class="mono">{{ source.pattern }}</span></template></T><T v-else k="删掉这条规则后，{dir}里匹配 {pattern} 的项都会重新出现为未跟踪，不只这一个。只想要这一个文件，可以直接把它加入版本控制（加入的文件不受忽略规则影响）。" :params="{ dir: dirLabel(source.dir) }"><template #pattern><span class="mono">{{ source.pattern }}</span></template></T></div>
    </template>
    <template v-else>
      <p class="dlg-desc" style="margin: 0">{{ t("它是被 svn 客户端配置里的 global-ignores 忽略的，这条规则不在工作副本里，OpenSvn 不改它。") }}</p>
      <div class="impact warn">{{ t("只想要这一个文件，可以直接把它加入版本控制（加入的文件不受忽略规则影响）。") }}</div>
    </template>
    <div v-if="error" class="note red"><span>{{ error }}</span></div>
    <template #footer>
      <Btn v-if="source && source.kind !== 'exact'" variant="out" :disabled="busy" @click="addOnly">{{ t("只加入这个文件") }}</Btn>
      <Btn variant="out" data-autofocus @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn v-if="source?.kind === 'exact'" variant="primary" :loading="busy" @click="unignoreExact">{{ t("不再忽略") }}</Btn>
      <Btn v-else-if="source?.kind === 'pattern'" variant="red" :loading="busy" @click="dropRule">{{ t("删除这条规则") }}</Btn>
    </template>
  </Dialog>
</template>

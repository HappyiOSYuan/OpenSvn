<script setup lang="ts">
import { T } from "../../i18n/T";
import { Check, ChevronRight, CircleAlert, CircleCheck, Info, Search, TriangleAlert } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import "../../styles/bulk.css";
import { useCopyPermsStore } from "../../stores/copyPerms";
import { useServerStore } from "../../stores/server";
import type { CopyChange, CopyTarget } from "../../api/types";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import CopyBtn from "./CopyBtn.vue";
import { listText, t } from "../../i18n";

const cp = useCopyPermsStore();
const sv = useServerStore();
/** Rows drawn per repository at once. */
const PAGE = 100;

// ---- 目标 ----
const repoQuery = ref("");
const others = computed(() => sv.repos.map((r) => r.name).filter((n) => n !== cp.source));
const usable = computed(() => others.value.filter((n) => cp.usedBy.has(n)));
const shownRepos = computed(() => {
  const q = repoQuery.value.trim().toLowerCase();
  return others.value.filter((n) => !q || n.toLowerCase().includes(q));
});
const PREFERS = [
  { value: "target" as const, get label() { return t("以目标仓库为准"); } },
  { value: "source" as const, get label() { return t("以来源仓库为准"); } },
];
/** Replacing with a source that has no rules empties the targets. */
const emptying = computed(() => cp.mode === "replace" && !cp.sourceRules);
watch(() => [cp.mode, cp.selected.length], () => (cp.confirmClear = false));

// ---- 变化 ----
const tab = ref<"list" | "diff">("list");
const kind = ref<"all" | CopyChange["kind"]>("all");
const query = ref("");
const opened = ref(new Set<string>());
const limits = ref<Record<string, number>>({});
const diffLimit = ref(600);
watch(
  () => cp.preview,
  (p) => {
    // The first two repositories with changes, and the blocked ones, start open.
    const changed = (p?.targets ?? []).filter((x) => x.changes.length);
    opened.value = new Set([...changed.slice(0, 2), ...changed.filter((x) => x.locked)].map((x) => x.repo));
    limits.value = {};
    diffLimit.value = 600;
  },
);
watch(
  () => cp.open,
  () => {
    repoQuery.value = query.value = "";
    tab.value = "list";
    kind.value = "all";
  },
);
const all = computed(() => cp.preview?.targets.flatMap((x) => x.changes) ?? []);
const count = (list: CopyChange[], k: CopyChange["kind"]) => list.filter((c) => c.kind === k).length;
const KINDS: Record<CopyChange["kind"], [string, string]> = {
  get added(): [string, string] { return ["ok", t("新增")]; },
  get modified(): [string, string] { return ["mod", t("修改")]; },
  get removed(): [string, string] { return ["conf", t("删除")]; },
};
const kindOpts = computed(() => [
  { value: "all" as const, label: t("全部 {n}", { n: all.value.length }) },
  ...(["added", "modified", "removed"] as const).map((k) => ({ value: k, label: `${KINDS[k][1]} ${count(all.value, k)}` })),
]);
const TABS = computed(() => [
  { value: "list" as const, label: t("逐条变化（{n}）", { n: all.value.length }) },
  { value: "diff" as const, label: t("authz 文件差异") },
]);
const filtering = computed(() => kind.value !== "all" || !!query.value.trim());
const groups = computed(() => {
  const q = query.value.trim().toLowerCase();
  return (cp.preview?.targets ?? [])
    .map((x) => {
      const whole = !q || x.repo.toLowerCase().includes(q);
      const items = x.changes.filter((c) => (kind.value === "all" || c.kind === kind.value) && (whole || c.path.toLowerCase().includes(q) || c.principal.toLowerCase().includes(q)));
      return { t: x, items };
    })
    .filter((g) => g.items.length || (!filtering.value && notes(g.t).length));
});
function notes(x: CopyTarget): string[] {
  const out: string[] = [];
  if (!x.uses_authz) out.push(t("这个仓库没有使用这份权限文件，复制过去的规则不会生效。"));
  if (x.missing_paths.length) out.push(t("这个仓库里没有这些目录：{list}", { list: listText(x.missing_paths) }));
  return out;
}
function toggle(repo: string) {
  const next = new Set(opened.value);
  if (!next.delete(repo)) next.add(repo);
  opened.value = next;
}
const access = (v: string) => (v === "rw" ? { cls: "rw", label: t("读写") } : v === "r" ? { cls: "r", label: t("只读") } : { cls: "no", label: t("无权限") });
const diffLines = computed(() => (cp.preview?.diff ?? "").replace(/\n$/, "").split("\n"));
const lineClass = (l: string) => (l.startsWith("@@") || l.startsWith("+++") || l.startsWith("---") ? "hk" : l.startsWith("+") ? "add" : l.startsWith("-") ? "del" : "");

// ---- 能不能保存 ----
const invalid = computed(() => !!cp.preview && !cp.preview.valid);
const invalidText = computed(() => cp.preview?.validate_output || cp.preview?.errors.map((e) => t("第 {line} 行：{message}", { line: e.line, message: e.message })).join("\n") || "");
const locked = computed(() => (cp.preview?.locked_out ? cp.preview.locked_repos : []));
const lockedChosen = computed(() => cp.selected.filter((r) => locked.value.includes(r)));
const mustConfirm = computed(() => !!cp.preview?.needs_confirm_clear);
const unchanged = computed(() => !!cp.preview && !cp.preview.changed);
const canSave = computed(() => !!cp.preview && !cp.busy && !invalid.value && !cp.preview.locked_out && !unchanged.value && (!mustConfirm.value || cp.confirmClear));
/** Rewriting a section drops the comments inside it. */
const rewrites = computed(() => all.value.length > 0);
</script>

<template>
  <Dialog :open="cp.open" :title="t('将 {name} 的权限复制到其他仓库', { name: cp.source })" :closable="!cp.saving" :backdrop-close="false" @close="cp.close()">
    <div class="wiz">
      <div class="wiz-steps">
        <span :class="['wstep', { cur: cp.step === 1 }]"><Check v-if="cp.step > 1" class="ic" />{{ t("选择目标与方式") }}</span>
        <i />
        <span :class="['wstep', { cur: cp.step === 2 }]">{{ t("逐条核对变化并保存") }}</span>
      </div>

      <!-- 1 -->
      <template v-if="cp.step === 1">
        <div class="wiz-body pick-step">
          <div :class="['note', cp.sourceRules ? 'info' : 'warn']">
            <component :is="cp.sourceRules ? Info : TriangleAlert" class="ic" />
            <div>
              <b>{{ cp.sourceRules ? t("只复制「仅对 {name} 生效」的 {n} 条规则", { name: cp.source, n: cp.sourceRules }) : t("{name} 没有自己的专属规则", { name: cp.source }) }}</b>
              {{ t("所有仓库共用的规则本来就对共用这份权限文件的仓库生效，不需要复制。") }}
            </div>
          </div>
          <div class="pick-box">
            <div class="line">
              <b>{{ t("已选 {n} 个", { n: cp.selected.length }) }}</b>
              <span>{{ others.length > usable.length ? t("{n} 个可用，{m} 个未使用此权限文件", { n: usable.length, m: others.length - usable.length }) : t("{n} 个可用", { n: usable.length }) }}</span>
              <span class="sp" />
              <Btn variant="out" size="xs" @click="cp.selected = [...usable]">{{ t("全选可用") }}</Btn>
              <Btn variant="out" size="xs" @click="cp.selected = []">{{ t("清空") }}</Btn>
              <label class="search-box"><Search class="ic" /><input v-model="repoQuery" class="input" type="text" spellcheck="false" :placeholder="t('搜索仓库名')" :aria-label="t('搜索目标仓库')" /></label>
            </div>
            <div class="pick-list" role="group" :aria-label="t('目标仓库')">
              <label v-for="n in shownRepos" :key="n" class="pick" :title="n">
                <input v-model="cp.selected" type="checkbox" :value="n" />
                <b>{{ n }}</b>
                <span v-if="!cp.usedBy.has(n)" class="tag sm mod" :title="t('这个仓库的 svnserve.conf 没有指向这份权限文件，复制过去不会生效')">{{ t("未使用此权限文件") }}</span>
                <span>{{ t("当前 {n} 条专属规则", { n: cp.ruleCount.get(n) ?? 0 }) }}</span>
              </label>
              <div v-if="!shownRepos.length" class="wiz-empty">{{ others.length ? t("没有匹配的仓库") : t("这个节点没有别的仓库") }}</div>
            </div>
          </div>
          <div class="wiz-modes" role="radiogroup" :aria-label="t('复制方式')">
            <label :class="['wiz-mode', { on: cp.mode === 'merge' }]"><input v-model="cp.mode" type="radio" value="merge" /><span><b>{{ t("把来源规则加进去") }}</b>{{ t("保留目标原有的规则") }}</span></label>
            <label :class="['wiz-mode', { on: cp.mode === 'replace' }]"><input v-model="cp.mode" type="radio" value="replace" /><span><b>{{ t("完全换成来源的规则") }}</b>{{ t("覆盖目标的专属规则") }}</span></label>
          </div>
          <div v-if="cp.mode === 'merge'" class="line"><span>{{ t("同一路径同一对象两边都有规则时") }}</span><Seg v-model="cp.prefer" :options="PREFERS" /></div>
        </div>
        <div class="wiz-fixed">
          <div v-if="sv.dirty" class="note warn">
            <TriangleAlert class="ic" />
            <div class="row" style="margin: 0">
              <span>{{ t("权限表里有改动还没保存。复制用的是已保存的文件，请先保存或放弃。") }}</span>
              <span class="line"><Btn variant="out" size="xs" @click="sv.discard()">{{ t("放弃改动") }}</Btn><Btn variant="out" size="xs" @click="cp.close(), sv.openReview()">{{ t("检查并保存") }}</Btn></span>
            </div>
          </div>
          <div v-if="emptying" class="note warn">
            <TriangleAlert class="ic" />
            <div><b>{{ t("替换后等于清空所选仓库的全部专属规则") }}</b><label class="chk"><input v-model="cp.confirmClear" type="checkbox" />{{ t("我知道这会清空所选仓库现有的专属规则") }}</label></div>
          </div>
          <div v-if="cp.error" class="note red" role="alert"><CircleAlert class="ic" /><div><span class="raw">{{ cp.error.message }}</span></div><CopyBtn :text="cp.error.message" :title="t('复制错误')" /></div>
        </div>
      </template>

      <!-- 2 -->
      <template v-else-if="cp.preview">
        <div class="wiz-body">
          <div v-if="cp.preview.case_mismatch_sections.length" class="note warn"><TriangleAlert class="ic" /><div>{{ t("这些规则段的仓库名大小写和实际仓库不一致，svn 不会应用它们：{list}", { list: listText(cp.preview.case_mismatch_sections) }) }}</div></div>
          <div v-if="rewrites" class="note"><Info class="ic" /><div>{{ t("被改到的规则段会重写，段里面原有的注释会丢掉。") }}</div></div>
          <div class="line">
            <Seg v-model="tab" :options="TABS" />
            <span class="sp" />
            <label v-if="tab === 'list'" class="search-box"><Search class="ic" /><input v-model="query" class="input" type="text" spellcheck="false" :placeholder="t('筛选仓库或路径')" :aria-label="t('筛选仓库或路径')" /></label>
          </div>
          <template v-if="tab === 'list'">
            <div><Seg v-model="kind" :options="kindOpts" /></div>
            <div v-for="g in groups" :key="g.t.repo" :data-repo="g.t.repo">
              <button type="button" class="chg-h" :aria-expanded="opened.has(g.t.repo)" @click="toggle(g.t.repo)">
                <ChevronRight class="ic" />
                <span class="name" :title="g.t.repo">{{ g.t.repo }}</span>
                <span v-if="!g.t.uses_authz" class="tag sm mod">{{ t("未使用此权限文件") }}</span>
                <span v-if="g.t.locked" class="tag sm conf">{{ t("没人能写入") }}</span>
                <template v-for="(k, key) in KINDS" :key="key"><span v-if="count(g.items, key)" :class="['tag', 'sm', k[0]]">{{ k[1] }} {{ count(g.items, key) }}</span></template>
                <span v-if="!g.t.changes.length" class="tag sm neu">{{ t("没有变化") }}</span>
              </button>
              <template v-if="opened.has(g.t.repo)">
                <div v-for="n in notes(g.t)" :key="n" class="chg-warn">{{ n }}</div>
                <div v-for="c in g.items.slice(0, limits[g.t.repo] ?? PAGE)" :key="`${c.path}\u0000${c.principal}`" class="chg-r">
                  <span :class="['tag', 'sm', KINDS[c.kind][0]]">{{ KINDS[c.kind][1] }}</span>
                  <span class="mono" :title="c.path">{{ c.path }}</span>
                  <span class="mono" :title="c.principal">{{ c.principal }}</span>
                  <span class="was">
                    <span v-if="c.before === null">{{ t("无规则") }}</span><span v-else :class="['perm-badge', access(c.before).cls]">{{ access(c.before).label }}</span>
                    <ChevronRight class="ic" :aria-label="t('改为')" />
                    <span v-if="c.after === null">{{ t("已移除") }}</span><span v-else :class="['perm-badge', access(c.after).cls]">{{ access(c.after).label }}</span>
                  </span>
                </div>
                <Btn v-if="g.items.length > (limits[g.t.repo] ?? PAGE)" variant="link" size="sm" @click="limits = { ...limits, [g.t.repo]: (limits[g.t.repo] ?? PAGE) + 200 }">{{ t("再显示一些（共 {n} 条）", { n: g.items.length }) }}</Btn>
              </template>
            </div>
            <div v-if="!groups.length" class="wiz-empty">{{ all.length ? t("没有匹配的变化") : t("所选仓库没有任何变化") }}</div>
          </template>
          <template v-else>
            <div class="wiz-diff"><div v-for="(l, i) in diffLines.slice(0, diffLimit)" :key="i" :class="lineClass(l)">{{ l || " " }}</div></div>
            <Btn v-if="diffLines.length > diffLimit" class="wiz-more" variant="link" size="sm" @click="diffLimit += 1000">{{ t("已显示 {shown} / {total} 行，再显示一些", { shown: diffLimit, total: diffLines.length }) }}</Btn>
          </template>
        </div>
        <div class="wiz-fixed">
          <div v-if="cp.notice" class="note warn" role="alert"><TriangleAlert class="ic" /><div>{{ cp.notice }}</div></div>
          <div v-if="cp.error" class="note red" role="alert"><CircleAlert class="ic" /><div><span class="raw">{{ cp.error.message }}</span></div><CopyBtn :text="cp.error.message" :title="t('复制错误')" /></div>
          <div v-if="invalid" class="note red" role="alert"><CircleAlert class="ic" /><div><b>{{ t("改出来的权限文件没有通过校验，不能保存") }}</b><span class="raw">{{ invalidText }}</span></div><CopyBtn :text="invalidText" :title="t('复制校验结果')" /></div>
          <div v-if="cp.preview.locked_out" class="note red" role="alert">
            <CircleAlert class="ic" />
            <div>
              <b>{{ t("无法保存：改动后这些仓库没有任何账号能写入") }}</b>
              <span class="raw">{{ listText(locked.map((r) => r || t("（新建的仓库）"))) }}</span>
              <Btn v-if="lockedChosen.length" variant="out" size="xs" @click="cp.drop(lockedChosen)">{{ t("去掉这 {n} 个再看", { n: lockedChosen.length }) }}</Btn>
              <span v-else>{{ t("请先给它们补上可写的账号或组。") }}</span>
            </div>
          </div>
          <div v-if="mustConfirm" class="note warn">
            <TriangleAlert class="ic" />
            <div><b>{{ t("替换后会清空这些仓库的专属规则") }}</b><label class="chk"><input v-model="cp.confirmClear" type="checkbox" />{{ t("我知道这会清空所选仓库现有的专属规则") }}</label></div>
          </div>
          <div v-if="unchanged" class="note"><Info class="ic" /><div>{{ t("没有需要改的内容。") }}</div></div>
          <div v-else-if="!invalid && !cp.preview.locked_out" class="note"><CircleCheck class="ic" /><div><T k="校验通过。保存前会自动备份 {authz}。"><template #authz><span class="mono">conf/authz</span></template></T></div></div>
        </div>
      </template>
    </div>

    <template #footer>
      <template v-if="cp.step === 1">
        <Btn variant="out" @click="cp.close()">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!cp.selected.length || sv.dirty || (emptying && !cp.confirmClear)" :loading="cp.busy" :title="cp.selected.length ? undefined : t('先选目标仓库')" @click="cp.check()">{{ cp.selected.length ? t("下一步：核对变化") : t("先选目标仓库") }}</Btn>
      </template>
      <template v-else>
        <Btn class="lead" variant="out" :disabled="cp.saving" @click="cp.back()">{{ t("上一步") }}</Btn>
        <Btn variant="out" :disabled="cp.saving" @click="cp.close()">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!canSave" :loading="cp.saving || cp.busy" @click="cp.save()">{{ t("确认保存") }}</Btn>
      </template>
    </template>
  </Dialog>
</template>

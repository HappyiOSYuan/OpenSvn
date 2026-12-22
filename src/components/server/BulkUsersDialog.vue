<script setup lang="ts">
import { T } from "../../i18n/T";
import { Check, CircleAlert, Copy, Download, FolderOpen, Info, KeyRound, Search, TriangleAlert, Upload, Users } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import "../../styles/bulk.css";
import { useBulkUsersStore } from "../../stores/bulkUsers";
import type { UserImportRow, UserImportStatus } from "../../api/types";
import { looksLikeFormula } from "../../utils/bulkList";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import CopyBtn from "./CopyBtn.vue";
import { listText, t } from "../../i18n";

const bu = useBulkUsersStore();
const STEPS = computed(() => [t("准备名单"), t("逐行核对"), t("写入账号"), t("保存密码")]);
const INPUTS = [
  { value: "paste" as const, get label() { return t("粘贴表格内容"); } },
  { value: "file" as const, get label() { return t("选择 CSV / 文本文件"); } },
];
const POLICIES = [
  { value: "skip" as const, get label() { return t("跳过（保持原样）"); } },
  { value: "add" as const, get label() { return t("只补上组和备注（不改密码）"); } },
];
/** Rows drawn at once; 2000 rows of a table are slow to lay out. */
const PAGE = 100;

const fileInput = ref<HTMLInputElement | null>(null);
function onFile(e: Event) {
  const el = e.target as HTMLInputElement;
  const f = el.files?.[0];
  if (f) void bu.pickFile(f);
  el.value = "";
}

// ---- 核对 ----
const filter = ref<"all" | UserImportStatus>("all");
const query = ref("");
const limit = ref(PAGE);
const pwQuery = ref("");
const pwLimit = ref(PAGE);
watch([filter, query], () => (limit.value = PAGE));
watch(pwQuery, () => (pwLimit.value = PAGE));
watch(
  () => bu.open,
  () => {
    filter.value = "all";
    query.value = pwQuery.value = "";
    limit.value = pwLimit.value = PAGE;
  },
);
const counts = computed(() => bu.preview?.counts ?? { new: 0, existing: 0, invalid: 0, duplicate: 0 });
const filters = computed(() => {
  const c = counts.value;
  return [
    { value: "all" as const, label: t("全部 {n}", { n: bu.preview?.rows.length ?? 0 }) },
    { value: "new" as const, label: t("新增 {n}", { n: c.new }) },
    { value: "existing" as const, label: t("已存在 {n}", { n: c.existing }) },
    { value: "duplicate" as const, label: t("重复 {n}", { n: c.duplicate }) },
    { value: "invalid" as const, label: t("无效 {n}", { n: c.invalid }) },
  ];
});
const shownRows = computed(() => {
  const q = query.value.trim().toLowerCase();
  return (bu.preview?.rows ?? []).filter((r) => (filter.value === "all" || r.status === filter.value) && (!q || [r.name, r.reason ?? "", r.note, ...r.groups].some((t) => t.toLowerCase().includes(q))));
});
const BADGE: Record<UserImportStatus, [string, string]> = {
  get new(): [string, string] { return ["ok", t("将新增")]; },
  get existing(): [string, string] { return ["neu", t("已存在")]; },
  get duplicate(): [string, string] { return ["mod", t("重复")]; },
  get invalid(): [string, string] { return ["conf", t("无效")]; },
};
function outcome(r: UserImportRow): string {
  if (r.status === "new") return r.password === "given" ? t("用名单里的密码") : t("自动生成密码");
  if (r.status !== "existing") return r.reason ?? "";
  if (bu.existing === "skip") return t("跳过，保持原样");
  const add = [...r.add_groups.map((g) => `@${g}`), ...(r.add_note ? [t("备注")] : [])];
  return add.length ? t("补上 {list}", { list: listText(add) }) : t("没有要补的");
}
const newGroups = computed(() => [...(bu.preview?.new_groups ?? []), ...(bu.existing === "add" ? (bu.preview?.new_groups_for_existing ?? []) : [])]);
const toAdd = computed(() => (bu.existing === "add" ? (bu.preview?.rows ?? []).filter((r) => r.status === "existing" && (r.add_groups.length || r.add_note)).length : 0));
/** Groups cannot be written while authz cannot be understood. */
const needsAuthz = computed(() => (bu.preview?.rows ?? []).some((r) => (r.status === "new" && r.groups.length) || (bu.existing === "add" && r.add_groups.length)));
const authzBad = computed(() => !!bu.preview?.authz_errors.length && needsAuthz.value);
const nothing = computed(() => !counts.value.new && !toAdd.value);
const canImport = computed(() => !bu.busy && !authzBad.value && !nothing.value && (!counts.value.invalid || bu.skipInvalid));
const importLabel = computed(() => (toAdd.value ? t("新增 {n} 位并补充 {m} 位", { n: counts.value.new, m: toAdd.value }) : t("导入 {n} 位新账号", { n: counts.value.new })));

// ---- 结果 ----
const shownPw = computed(() => {
  const q = pwQuery.value.trim().toLowerCase();
  return bu.rows.filter((r) => !q || [r.name, r.note, ...r.groups].some((t) => t.toLowerCase().includes(q)));
});
const formula = computed(() => bu.rows.filter((r) => looksLikeFormula(r.password)).length);
const tally = computed(() => {
  const r = bu.result;
  if (!r) return [];
  const n = (a: string) => r.existing.filter((e) => e.action === a).length;
  const ignored = r.skipped_invalid.length + r.skipped_duplicate.length;
  return [
    t("新增 {n} 位", { n: r.created.length }),
    n("updated") ? t("已补组和备注 {n} 位", { n: n("updated") }) : "",
    n("unchanged") ? t("没有要补的 {n} 位", { n: n("unchanged") }) : "",
    n("skipped") ? t("跳过已存在 {n} 位", { n: n("skipped") }) : "",
    r.groups_created.length ? t("新建 {n} 个组", { n: r.groups_created.length }) : "",
    ignored ? t("忽略重复和无效 {n} 行", { n: ignored }) : "",
  ].filter(Boolean);
});
const sasl = computed(() => (bu.step === 4 ? bu.result?.sasl_repos : bu.preview?.sasl_repos) ?? []);
</script>

<template>
  <Dialog :open="bu.open" :title="t('批量导入用户')" :closable="bu.step !== 3" :backdrop-close="bu.step !== 2" @close="bu.close()">
    <div class="wiz">
      <div class="wiz-steps">
        <template v-for="(s, i) in STEPS" :key="s">
          <i v-if="i" />
          <span :class="['wstep', { cur: bu.step === i + 1 }]" :aria-current="bu.step === i + 1 ? 'step' : undefined"><Check v-if="bu.step > i + 1" class="ic" />{{ s }}</span>
        </template>
        <span class="node" :title="bu.nodeName">{{ bu.nodeName }}</span>
      </div>

      <!-- 1 -->
      <template v-if="bu.step === 1">
        <div class="wiz-body">
          <div><Seg v-model="bu.input" :options="INPUTS" /></div>
          <p class="hint"><T k="支持的列：{user}、{password}（可空，空着自动生成）、{groups}（多个用空格或分号隔开）、{note}。首行是表头时按表头认列，否则按这个顺序。一次最多 2000 行、512 KB。"><template #user><b>{{ t("用户名") }}</b></template><template #password><b>{{ t("密码") }}</b></template><template #groups><b>{{ t("组") }}</b></template><template #note><b>{{ t("备注") }}</b></template></T></p>
          <textarea v-if="bu.input === 'paste'" v-model="bu.pasted" data-autofocus spellcheck="false" autocomplete="off" :aria-label="t('名单内容')" :placeholder="t('从 Excel 里复制单元格后粘贴到这里，例如\n用户名\t密码\t组\t备注\nli.an\t\tbackend\t清算中台研发')" />
          <div v-else class="wiz-file">
            <template v-if="bu.file">
              <b>{{ t("已选择：{name}", { name: bu.file.name }) }}</b>
              <span>{{ t("按 {encoding} 编码读取", { encoding: bu.file.encoding }) }}</span>
              <pre>{{ bu.file.text.split("\n").slice(0, 4).join("\n") }}</pre>
            </template>
            <span v-else>{{ t("CSV 或制表符分隔的文本，UTF-8 或 GBK（Excel 中文版另存的 CSV）都可以。") }}</span>
            <Btn variant="out" size="sm" @click="fileInput?.click()"><FolderOpen class="ic sm" />{{ bu.file ? t("更换文件…") : t("选择文件…") }}</Btn>
            <input ref="fileInput" type="file" accept=".csv,.tsv,.txt,text/csv,text/plain" hidden :aria-label="t('名单文件')" @change="onFile" />
          </div>
          <div class="note"><KeyRound class="ic" /><div><T k="新账号的密码（名单自带的和自动生成的）会在最后一步统一显示这一次。写入前会自动备份 {passwd} 和 {authz}。"><template #passwd><span class="mono">conf/passwd</span></template><template #authz><span class="mono">conf/authz</span></template></T></div></div>
        </div>
        <div class="wiz-fixed">
          <div v-if="bu.tooBig || bu.fileError" class="note red" role="alert"><CircleAlert class="ic" /><div>{{ bu.tooBig || bu.fileError }}</div></div>
          <div v-if="bu.input === 'file' && bu.file?.garbled" class="note warn" role="alert"><TriangleAlert class="ic" /><div>{{ t("文件里的文字像是乱码。请在下一步核对中文，或另存为 CSV UTF-8 后重新选择。") }}</div></div>
          <div v-if="bu.error" class="note red" role="alert"><CircleAlert class="ic" /><div><span class="raw">{{ bu.error.message }}</span></div><CopyBtn :text="bu.error.message" :title="t('复制错误')" /></div>
        </div>
      </template>

      <!-- 2 -->
      <template v-else-if="bu.step === 2 && bu.preview">
        <div class="wiz-body">
          <div v-if="newGroups.length" class="note info">
            <Users class="ic" />
            <div><b>{{ t("将新建 {n} 个组", { n: newGroups.length }) }}</b><span class="wiz-gchips"><span v-for="g in newGroups" :key="g" class="gchip">@{{ g }}</span></span><span> {{ t("新建的组还没有任何仓库权限，导入后到仓库的权限表里设置。") }}</span></div>
          </div>
          <div v-if="bu.preview.ignored_columns.length" class="note warn"><TriangleAlert class="ic" /><div>{{ t("这些列没有用上：{list}", { list: listText(bu.preview.ignored_columns) }) }}</div></div>
          <div v-if="sasl.length" class="note warn"><TriangleAlert class="ic" /><div>{{ t("这些仓库使用 SASL 登录，新账号对它们不起作用：{list}", { list: listText(sasl) }) }}</div></div>
          <div class="line">
            <Seg v-model="filter" :options="filters" />
            <span class="sp" />
            <label class="search-box"><Search class="ic" /><input v-model="query" class="input" type="text" spellcheck="false" :placeholder="t('搜索用户名、组或原因')" :aria-label="t('搜索名单')" /></label>
          </div>
          <table class="wiz-tbl fix">
            <colgroup><col style="width: 44px" /><col style="width: 20%" /><col style="width: 72px" /><col style="width: 17%" /><col style="width: 15%" /><col /></colgroup>
            <thead><tr><th>{{ t("行号") }}</th><th>{{ t("用户名") }}</th><th>{{ t("密码") }}</th><th>{{ t("组") }}</th><th>{{ t("备注") }}</th><th>{{ t("核对结果") }}</th></tr></thead>
            <tbody>
              <tr v-for="r in shownRows.slice(0, limit)" :key="r.line" :class="{ bad: r.status === 'invalid' }">
                <td class="nw">{{ r.line }}</td>
                <td class="cut mono" :title="r.name">{{ r.name || "—" }}</td>
                <td class="nw">{{ r.status === "existing" ? t("不改密码") : r.password === "given" ? t("名单自带") : r.password === "generate" ? t("自动生成") : "—" }}</td>
                <td class="cut mono" :title="r.groups.join(' ')">{{ r.groups.length ? r.groups.map((g) => `@${g}`).join(" ") : "—" }}</td>
                <td class="cut" :title="r.note">{{ r.note || "—" }}</td>
                <td class="why"><span :class="['tag', 'sm', BADGE[r.status][0]]">{{ BADGE[r.status][1] }}</span><span v-if="r.disabled" class="tag sm mod">{{ t("已停用") }}</span>{{ outcome(r) }}</td>
              </tr>
            </tbody>
          </table>
          <div v-if="!shownRows.length" class="wiz-empty">{{ t("没有匹配的行") }}</div>
          <Btn v-if="shownRows.length > limit" class="wiz-more" variant="link" size="sm" @click="limit += 200">{{ t("已显示 {shown} / {total} 行，再显示一些", { shown: limit, total: shownRows.length }) }}</Btn>
        </div>
        <div class="wiz-fixed">
          <div v-if="bu.notice" class="note warn" role="alert"><TriangleAlert class="ic" /><div>{{ bu.notice }}</div></div>
          <div v-if="bu.error" class="note red" role="alert"><CircleAlert class="ic" /><div><span class="raw">{{ bu.error.message }}</span></div><CopyBtn :text="bu.error.message" :title="t('复制错误')" /></div>
          <div v-if="authzBad" class="note red" role="alert">
            <CircleAlert class="ic" />
            <div><b>{{ t("现在不能导入：权限文件 conf/authz 有错误，账号加不进组") }}</b><span class="raw">{{ bu.preview.authz_errors.map((e) => t("第 {line} 行：{message}", { line: e.line, message: e.message })).join("\n") }}</span>{{ t("先到仓库权限页的「原文」里改好，或去掉名单里的组。") }}</div>
          </div>
          <div v-if="counts.existing" class="line"><span>{{ t("已存在的 {n} 个账号", { n: counts.existing }) }}</span><Seg v-model="bu.existing" :options="POLICIES" /></div>
          <div v-if="counts.invalid" class="note red">
            <TriangleAlert class="ic" />
            <div class="row" style="margin: 0">
              <label class="chk"><input v-model="bu.skipInvalid" type="checkbox" />{{ t("跳过这 {n} 行无效数据，只处理其余的行", { n: counts.invalid }) }}</label>
              <Btn variant="out" size="xs" @click="(filter = 'invalid'), (query = '')">{{ t("只看无效原因") }}</Btn>
            </div>
          </div>
          <div v-if="nothing" class="note"><Info class="ic" /><div>{{ counts.existing && bu.existing === "skip" ? t("没有可导入的内容：名单里没有新账号，已存在的账号现在选的是跳过。") : t("没有可导入的内容：名单里没有新账号。") }}</div></div>
        </div>
      </template>

      <!-- 3 -->
      <template v-else-if="bu.step === 3">
        <div class="wiz-body" aria-busy="true">
          <div class="note info"><Upload class="ic" /><div><b>{{ t("正在写入账号与组…") }}</b>{{ t("会先备份 conf/passwd 和 conf/authz。请稍候。") }}</div></div>
          <div class="prog-track ind" role="progressbar" :aria-label="t('正在写入')"><div class="prog-fill" style="width: 34%" /></div>
        </div>
      </template>

      <!-- 4 -->
      <template v-else-if="bu.step === 4 && bu.result">
        <div class="wiz-body">
          <div v-if="bu.rows.length" class="note warn"><TriangleAlert class="ic" /><div><b>{{ t("新账号的密码只显示这一次，请立即复制全部或保存成文件") }}</b>{{ t("关闭这个窗口后无法再次查看，只能逐个重置。") }}</div></div>
          <div v-else class="note info"><Check class="ic" /><div><b>{{ t("导入完成") }}</b>{{ t("没有新建账号，没有要保存的密码。") }}</div></div>
          <div v-if="formula" class="note"><Info class="ic" /><div>{{ t("有 {n} 个密码以 = + - @ 开头，表格软件会当成公式。保存时改用制表符分隔的 .txt 文件，密码原样不变。", { n: formula }) }}</div></div>
          <div class="line"><span v-for="x in tally" :key="x" class="tag neu">{{ x }}</span></div>
          <div v-if="sasl.length" class="note warn"><TriangleAlert class="ic" /><div>{{ t("这些仓库使用 SASL 登录，新账号对它们不起作用：{list}", { list: listText(sasl) }) }}</div></div>
          <template v-if="bu.rows.length">
            <div class="line">
              <b>{{ t("新账号密码（{n} 位）", { n: bu.rows.length }) }}</b>
              <span v-if="bu.kept" class="tag sm ok">{{ t("已复制或保存") }}</span>
              <span class="sp" />
              <label class="search-box"><Search class="ic" /><input v-model="pwQuery" class="input" type="text" spellcheck="false" :placeholder="t('搜索用户名或组')" :aria-label="t('搜索新账号')" /></label>
            </div>
            <table class="wiz-tbl">
              <thead><tr><th>{{ t("用户名") }}</th><th>{{ t("密码") }}</th><th>{{ t("来源") }}</th><th>{{ t("组") }}</th><th>{{ t("备注") }}</th><th class="cp"><span class="sr-only">{{ t("复制") }}</span></th></tr></thead>
              <tbody>
                <tr v-for="r in shownPw.slice(0, pwLimit)" :key="r.name">
                  <td class="cut mono" :title="r.name">{{ r.name }}</td>
                  <td class="secret">{{ r.password }}</td>
                  <td class="nw">{{ r.generated ? t("自动生成") : t("名单自带") }}</td>
                  <td class="cut mono" :title="r.groups.join(' ')">{{ r.groups.map((g) => `@${g}`).join(" ") || "—" }}</td>
                  <td class="cut" :title="r.note">{{ r.note || "—" }}</td>
                  <td class="cp"><CopyBtn :text="`${r.name}\t${r.password}`" :title="t('复制 {name} 这一行', { name: r.name })" /></td>
                </tr>
              </tbody>
            </table>
            <Btn v-if="shownPw.length > pwLimit" class="wiz-more" variant="link" size="sm" @click="pwLimit += 200">{{ t("已显示 {shown} / {total} 位，再显示一些（复制和保存包含全部）", { shown: pwLimit, total: shownPw.length }) }}</Btn>
          </template>
        </div>
        <div class="wiz-fixed">
          <div v-if="bu.error" class="note red" role="alert"><CircleAlert class="ic" /><div><b>{{ t("没能保存文件") }}</b><span class="raw">{{ bu.error.message }}</span></div><CopyBtn :text="bu.error.message" :title="t('复制错误')" /></div>
          <div v-if="bu.warnClose" class="note red" role="alert"><CircleAlert class="ic" /><div>{{ t("还没有复制或保存这批新账号的密码，关闭后无法再次查看。确定要直接关闭吗？") }}</div></div>
          <div v-if="bu.rows.length" class="line">
            <span class="sp" />
            <Btn variant="out" size="sm" @click="bu.copyAll()"><Copy class="ic sm" />{{ t("复制全部") }}</Btn>
            <Btn variant="out" size="sm" @click="bu.saveFile()"><Download class="ic sm" />{{ formula ? t("保存为文件（TXT）…") : t("保存为文件（CSV）…") }}</Btn>
          </div>
        </div>
      </template>
    </div>

    <template #footer>
      <template v-if="bu.step === 1">
        <Btn variant="out" @click="bu.close()">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!bu.text.trim() || !!bu.tooBig" :loading="bu.busy" @click="bu.check()">{{ t("下一步：逐行核对") }}</Btn>
      </template>
      <template v-else-if="bu.step === 2">
        <Btn class="lead" variant="out" @click="(bu.step = 1), (bu.error = null), (bu.notice = '')">{{ t("上一步") }}</Btn>
        <Btn variant="out" @click="bu.close()">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!canImport" :loading="bu.busy" @click="bu.run()">{{ importLabel }}</Btn>
      </template>
      <Btn v-else-if="bu.step === 3" variant="out" disabled>{{ t("正在写入…") }}</Btn>
      <template v-else-if="bu.warnClose">
        <Btn class="lead" variant="red-soft" @click="bu.close(true)">{{ t("确认不保存直接关闭") }}</Btn>
        <Btn variant="primary" @click="bu.stay()">{{ t("继续查看密码") }}</Btn>
      </template>
      <Btn v-else variant="primary" @click="bu.close()">{{ t("完成") }}</Btn>
    </template>
  </Dialog>
</template>

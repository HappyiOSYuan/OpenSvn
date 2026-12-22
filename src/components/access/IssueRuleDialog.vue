<script setup lang="ts">
import { CircleAlert, ExternalLink, Info, Ticket } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { bugtraqMatch, bugtraqValidate, svnLog, toCommandError } from "../../api/svn";
import type { BugtraqManualRule, BugtraqMatch, BugtraqRule } from "../../api/types";
import { useAccessStore } from "../../stores/access";
import { useWorkspaceStore } from "../../stores/workspace";
import { segments } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { t } from "../../i18n";

/** 问题单规则对话框（handoff 6.4）：选格式、填地址，下面用最近 3 条提交说明即时预览。 */
const props = defineProps<{ path: string | null }>();
const emit = defineEmits<{ close: [] }>();
const access = useAccessStore();
const ws = useWorkspaceStore();

const format = ref<BugtraqManualRule["format"]>("prefix");
const prefix = ref("");
const regex = ref("");
const url = ref("");
const recent = ref<string[]>([]);
const preview = ref<{ text: string; matches: BugtraqMatch[] }[]>([]);
const err = ref("");
const existing = computed(() => (props.path ? access.rules[props.path]?.manual ?? null : null));
const name = computed(() => ws.list.find((w) => w.path === props.path)?.name ?? "");

watch(
  () => props.path,
  async (p) => {
    if (!p) return;
    const m = access.rules[p]?.manual;
    format.value = m?.format ?? "prefix";
    prefix.value = m?.prefix ?? "";
    regex.value = m?.regex ?? "";
    url.value = m?.url ?? "";
    err.value = "";
    preview.value = [];
    try {
      recent.value = (await svnLog(p, { limit: 3 })).map((e) => e.message);
    } catch {
      recent.value = [];
    }
    void refresh();
  },
  { immediate: true },
);

const FORMATS: { v: BugtraqManualRule["format"]; l: () => string }[] = [
  { v: "hash", l: () => "#123" },
  { v: "bracket", l: () => "[123]" },
  { v: "prefix", l: () => `${prefix.value.trim() || "ABC"}-123` },
  { v: "custom", l: () => t("自定义") },
];
const manual = computed<BugtraqManualRule>(() => ({ format: format.value, prefix: format.value === "prefix" ? prefix.value.trim() || null : null, regex: format.value === "custom" ? regex.value.trim() || null : null, url: url.value.trim() }));
const urlOk = computed(() => url.value.includes("%BUGID%"));
const formatOk = computed(() => (format.value === "prefix" ? !!prefix.value.trim() : format.value === "custom" ? !!regex.value.trim() : true));
const complete = computed(() => !!url.value.trim() && formatOk.value);
const urlErr = computed(() => (url.value.trim() && !urlOk.value ? t("地址里要有 %BUGID%，用来放问题单号") : ""));
const canSave = computed(() => complete.value && urlOk.value && !err.value);

let timer = 0;
let seq = 0;
watch([format, prefix, regex, url], () => {
  window.clearTimeout(timer);
  timer = window.setTimeout(refresh, 180);
});
async function refresh() {
  const my = ++seq;
  err.value = "";
  if (!complete.value || !urlOk.value) {
    preview.value = [];
    return;
  }
  let rule: BugtraqRule;
  try {
    rule = await bugtraqValidate({ manual: manual.value });
  } catch (e) {
    if (my !== seq) return;
    err.value = toCommandError(e).message.split("\n")[0];
    preview.value = [];
    return;
  }
  const out: { text: string; matches: BugtraqMatch[] }[] = [];
  for (const text of recent.value) {
    try {
      out.push({ text, matches: await bugtraqMatch(text, rule) });
    } catch {
      out.push({ text, matches: [] });
    }
  }
  if (my === seq) preview.value = out;
}
const firstHit = computed(() => preview.value.flatMap((p) => p.matches)[0] ?? null);
const note = computed(() => (!complete.value || !urlOk.value ? t("填好格式和地址后，这里会显示效果") : err.value ? "" : firstHit.value ? t("{text} 会打开 {url}", { text: firstHit.value.text, url: firstHit.value.url }) : t("最近的提交说明里没有匹配到，检查一下格式")));

const busy = ref(false);
async function save() {
  if (!props.path || !canSave.value) return;
  busy.value = true;
  try {
    await access.saveManual(props.path, manual.value);
    emit("close");
  } catch (e) {
    err.value = toCommandError(e).message;
  } finally {
    busy.value = false;
  }
}
async function remove() {
  if (!props.path) return;
  await access.removeManual(props.path);
  emit("close");
}
function onPrefix(e: Event) {
  prefix.value = (e.target as HTMLInputElement).value.toUpperCase();
}
</script>

<template>
  <Dialog :open="!!path" :title="existing ? t('编辑问题单规则') : t('设置问题单规则')" :width="600" :icon="Ticket" :split="!!existing" @close="emit('close')">
    <div class="rb-dlg ah-isd">
      <p class="dlg-desc">{{ t("{name}：提交说明里符合格式的文字会变成链接。这个规则只在这台电脑上生效；仓库里设了 bugtraq 属性时以仓库的为准。", { name }) }}</p>
      <div class="fld top">
        <label>{{ t("格式") }}</label>
        <div>
          <div class="ah-pre" role="radiogroup" :aria-label="t('问题单号的格式')">
            <button v-for="f in FORMATS" :key="f.v" type="button" role="radio" :aria-checked="format === f.v" :class="['o', { on: format === f.v }]" @click="format = f.v"><span class="rd" /><span class="mono">{{ f.l() }}</span></button>
          </div>
        </div>
      </div>
      <div v-if="format === 'prefix'" class="fld">
        <label for="is-prefix">{{ t("前缀") }}</label>
        <div><input id="is-prefix" :value="prefix" class="inp mono ah-short" type="text" :placeholder="t('例如 OPS')" spellcheck="false" autocapitalize="characters" data-autofocus @input="onPrefix" /></div>
      </div>
      <div v-if="format === 'custom'" class="fld top">
        <label for="is-regex">{{ t("正则") }}</label>
        <div>
          <input id="is-regex" v-model="regex" :class="['inp', 'mono', { err: !!err }]" type="text" :placeholder="t('例如 {sample}', { sample: '\\b(PROJ-\\d+)\\b' })" spellcheck="false" data-autofocus />
          <div class="fh" style="font-family: var(--ui)">{{ t("有括号时用第一个括号里的内容当问题单号，没有括号就用整段匹配") }}</div>
        </div>
      </div>
      <div class="fld top">
        <label for="is-url">{{ t("地址") }}</label>
        <div>
          <input id="is-url" v-model="url" :class="['inp', 'mono', { err: !!urlErr }]" type="text" placeholder="https://jira.example.com/browse/%BUGID%" spellcheck="false" autocapitalize="off" />
          <div v-if="urlErr" class="fe"><CircleAlert />{{ urlErr }}</div>
          <div v-else class="fh" style="font-family: var(--ui)">{{ t("用 %BUGID% 代表问题单号") }}</div>
        </div>
      </div>
      <div v-if="err" class="note red ah-iserr" role="alert"><CircleAlert class="ic" /><span>{{ err }}</span></div>
      <div class="ah-pv" :aria-label="t('预览')">
        <div class="h">{{ t("预览") }}<span class="muted">{{ t("最近 {n} 条提交说明", { n: recent.length || 3 }) }}</span></div>
        <template v-if="preview.length">
          <div v-for="(p, i) in preview" :key="i" :class="['ah-pvr', { hit: p.matches.length }]">
            <span class="rv">{{ p.matches.length ? t("命中") : "" }}</span>
            <span class="m"><template v-for="(s, j) in segments(p.text, p.matches, '')" :key="j"><span v-if="s.link" class="iss">{{ s.text }}</span><template v-else>{{ s.text }}</template></template></span>
          </div>
        </template>
        <div v-else-if="recent.length && complete" class="ah-pvr"><span class="rv" /><span class="m">{{ err ? "" : "…" }}</span></div>
        <div v-else-if="!recent.length" class="ah-pvr"><span class="rv" /><span class="m">{{ t("还没有可预览的提交说明") }}</span></div>
        <div v-if="note" class="ah-pvf"><component :is="firstHit ? ExternalLink : Info" /><span :class="{ mono: !!firstHit }">{{ note }}</span></div>
      </div>
    </div>
    <template #footer>
      <Btn v-if="existing" variant="red-soft" @click="remove">{{ t("删除") }}</Btn>
      <Btn variant="out" @click="emit('close')">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" :disabled="!canSave" @click="save">{{ t("保存") }}</Btn>
    </template>
  </Dialog>
</template>

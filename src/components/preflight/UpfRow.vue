<script setup lang="ts">
import { t } from "../../i18n";
import { Binary, ChevronRight, FileX, FolderInput, HardDrive, History, List, Server, TriangleAlert, Check } from "lucide-vue-next";
import { computed } from "vue";
import { useRouter } from "vue-router";
import type { DiffFile, PreflightChoice, PreflightFile } from "../../api/types";
import { useUpfStore } from "../../stores/upf";
import { formatSize, shortDateTime } from "../../utils/format";
import { consequence, categoryOf, mineFact, nameDir, serverFact, showPath } from "../../utils/upf";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import UpfLines from "./UpfLines.vue";

const props = defineProps<{ f: PreflightFile; narrow: boolean }>();
const upf = useUpfStore();
const router = useRouter();

const p = computed(() => props.f.path);
const nd = computed(() => nameDir(props.f.path));
const choice = computed(() => upf.choiceOf(props.f));
const open = computed(() => upf.panel.openRows.includes(p.value));
const sel = computed(() => upf.panel.sel.includes(p.value));
const cat = computed(() => categoryOf(props.f));
const mine = computed(() => mineFact(props.f));
const srv = computed(() => serverFact(props.f, props.narrow));
const cq = computed(() => consequence(props.f, choice.value));
const detail = computed(() => upf.panel.detail[p.value]);
const delay = computed(() => upf.panel.delay[p.value] ?? 0);
const badge = computed(() => (props.f.local_status === "deleted" ? ["D", "D"] : props.f.local_status === "same_name_added" ? ["A", "A"] : props.f.local_status === "property" ? ["P", "P"] : ["M", "M"]));
const newest = computed(() => props.f.incoming[0] ?? null);
const tab = computed({
  get: () => upf.panel.tab[p.value] ?? "pair",
  set: (v) => (upf.panel.tab[p.value] = v),
});

const choiceOptions = computed(() => {
  const f = props.f;
  const noLocal = !upf.allowed(f, "local");
  const noServer = !upf.allowed(f, "server");
  return [
    { value: "later" as PreflightChoice, label: t("更新后再看") },
    { value: "local" as PreflightChoice, label: t("以本地为准"), disabled: noLocal, title: noLocal ? t("svn 在更新时不能保留你的整个文件") : undefined },
    { value: "server" as PreflightChoice, label: t("以服务器为准"), disabled: noServer },
  ];
});

const textual = computed(() => props.f.hint === "text" || props.f.hint === "both_added");
const tabOptions = computed(() =>
  textual.value && props.f.hint === "text"
    ? [
        { value: "pair" as const, label: t("两边对照") },
        { value: "local" as const, label: t("我的改动") },
        { value: "server" as const, label: t("服务器的改动") },
      ]
    : [
        { value: "local" as const, label: t("我的改动") },
        { value: "server" as const, label: t("服务器的改动") },
      ],
);
const shownTab = computed(() => (tabOptions.value.some((o) => o.value === tab.value) ? tab.value : tabOptions.value[0].value));
const hideLocal = computed(() => props.f.local_status === "deleted" || props.f.local_status === "same_name_added");

const mineText = computed(() => {
  const m = mine.value;
  if (m.kind === "num") return t("+{a} −{d}，还没提交", { a: m.a, d: m.d });
  return t("{text}，还没提交", { text: m.text });
});
const sizes = computed(() => ({
  base: detail.value?.local?.base_size ?? detail.value?.server?.base_size ?? null,
  mine: detail.value?.local?.size ?? null,
  srv: detail.value?.server?.size ?? null,
}));
const sz = (n: number | null | undefined) => (n == null ? "" : formatSize(n));

/** 属性：把两边的改动按属性名并起来。 */
const propRows = computed(() => {
  const names = new Set<string>();
  for (const d of [detail.value?.local, detail.value?.server] as (DiffFile | null | undefined)[]) for (const c of d?.props ?? []) names.add(c.name);
  return [...names].map((name) => {
    const l = detail.value?.local?.props.find((c) => c.name === name);
    const s = detail.value?.server?.props.find((c) => c.name === name);
    const lines = (v: string | null | undefined) => (v ?? "").split("\n").filter((x) => x !== "");
    const base = lines(l?.old ?? s?.old);
    return { name, base, mine: lines(l?.new ?? l?.old ?? s?.old), srv: lines(s?.new ?? s?.old ?? l?.old), mineChg: l ? new Set(lines(l.new).filter((x) => !base.includes(x))) : new Set<string>(), srvChg: s ? new Set(lines(s.new).filter((x) => !base.includes(x))) : new Set<string>() };
  });
});

function toggle() {
  upf.toggleRow(props.f);
}
function onKey(e: KeyboardEvent) {
  if (e.target !== e.currentTarget) return;
  if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    toggle();
  }
}
function viewHistory() {
  upf.cancel();
  void router.push({ name: "history", query: { incoming: "1" } });
}
</script>

<template>
  <div :class="['upf-r', { open, sel }]" :data-path="f.path">
    <div class="upf-rh" role="button" tabindex="0" :aria-expanded="open" @click="toggle" @keydown="onKey">
      <span :class="['cb', { on: sel }]" role="checkbox" :aria-checked="sel" :title="t('勾选后可以一起设')" @click.stop="upf.toggleSel(f.path)"><Check v-if="sel" class="ic" /></span>
      <span class="upf-chev"><ChevronRight /></span>
      <span :class="['badge', badge[0]]">{{ badge[1] }}</span>
      <span class="upf-n"><span class="upf-nm" :title="showPath(f.path)">{{ nd.name }}</span><span class="upf-dir">{{ nd.dir ? `\u200e${nd.dir}\u200e` : "" }}</span></span>
      <Seg :model-value="choice" :options="choiceOptions" :data-up="choice" :style="{ '--d': delay + 'ms' }" @click.stop @update:model-value="upf.setChoice(f, $event)" />
    </div>
    <div class="upf-facts">
      <span :class="['upf-ov', cat.tone]">{{ cat.label }}<em v-if="cat.note">{{ cat.note }}</em></span>
      <span class="upf-f"><HardDrive />{{ t('你', { ctx: 'row' }) }}<span><span v-if="mine.kind === 'num'" class="num"><span class="a">+{{ mine.a }}</span> <span class="d">−{{ mine.d }}</span></span><template v-else>{{ mine.text }}</template></span></span>
      <span class="upf-f"><Server />{{ t('服务器') }}<span><b v-if="srv.rev" class="mono">{{ srv.rev }}</b><span v-if="srv.who">{{ srv.who }}</span><span v-if="srv.more">{{ srv.more }}</span></span></span>
    </div>
    <Transition name="upf-cq">
      <div v-if="cq" :key="choice" :class="['upf-cq', choice]"><HardDrive v-if="choice === 'local'" /><Server v-else /><span>{{ cq }}</span></div>
    </Transition>
    <div class="upf-det">
      <div v-if="open || detail" class="upf-det-in" :inert="!open">
        <div class="upf-who">
          <div class="w mine"><HardDrive /><b>{{ t('你') }}</b><span class="ell">{{ mineText }}</span></div>
          <div v-if="newest" class="w srv" :title="newest.summary"><Server /><b>r{{ newest.revision }}</b><span class="nw">{{ newest.author }}  {{ shortDateTime(newest.date) }}</span><span class="ell m">{{ newest.summary }}</span></div>
          <div v-else class="w srv"><Server /><b>{{ t('服务器') }}</b><span class="ell">{{ t('r{target} 之前改过它', { target: upf.panel.pf?.target ?? "" }) }}</span></div>
        </div>

        <!-- 提示：每类文件各一句 -->
        <div v-if="f.hint === 'binary'" class="upf-say"><Binary /><span>{{ t('二进制文件 svn 不能合并。照常更新会成为二进制冲突，到冲突页也只能整个选一边，所以可以现在就定。') }}</span></div>
        <div v-else-if="f.hint === 'property'" class="upf-say"><List /><span>{{ t('只涉及属性，文件内容不受影响。照常更新会成为属性冲突。') }}</span></div>
        <div v-else-if="f.hint === 'local_edit_server_delete'" class="upf-say warn"><FolderInput /><span>{{ t('服务器上这个文件已经被删除或搬走了，而你改过它。照常更新会成为树冲突，到冲突页可以决定保留你的改动。') }}</span></div>
        <div v-else-if="f.hint === 'local_delete_server_edit'" class="upf-say"><FileX /><span>{{ t('你直接在磁盘上删了它，没有用 svn 删除，所以 svn 还当它是版本库里的文件。照常更新会把它放回来，内容是服务器上的新版本。想删掉它，选「以本地为准」。') }}</span></div>
        <div v-else-if="f.hint === 'both_added'" class="upf-say warn"><TriangleAlert /><span>{{ t('你这里新增了一个同名文件，服务器上也新增了一个。照常更新会成为树冲突，到冲突页再选留哪一个。') }}</span></div>

        <!-- 二进制：三个大小 -->
        <div v-if="f.hint === 'binary'" class="upf-thr">
          <figure class="upf-th base"><div class="upf-thb"><Binary /></div><figcaption><b>{{ t('更新前共同版本') }}</b><span class="mono">{{ sz(sizes.base) }}</span></figcaption></figure>
          <figure class="upf-th mine"><div class="upf-thb"><Binary /></div><figcaption><b>{{ t('你的') }}</b><span class="mono">{{ sz(sizes.mine) }}</span></figcaption></figure>
          <figure class="upf-th srv"><div class="upf-thb"><Binary /></div><figcaption><b>{{ newest ? t("服务器 r{rev}", { rev: newest.revision }) : t("服务器") }}</b><span class="mono">{{ sz(sizes.srv) }}</span></figcaption></figure>
        </div>

        <!-- 属性：三列值 -->
        <template v-else-if="f.hint === 'property'">
          <div v-if="detail?.phase === 'loading'" class="upf-say"><span>{{ t('正在读取两边的属性…') }}</span></div>
          <template v-else>
            <div v-for="r in propRows" :key="r.name" class="upf-prop">
              <div class="upf-pn mono">{{ r.name }}</div>
              <div class="upf-pcs">
                <div class="upf-pc base"><div class="lab">{{ t('更新前共同值') }}</div><div v-for="(v, i) in r.base" :key="i" class="pv">{{ v }}</div><div v-if="!r.base.length" class="pv muted">{{ t('（空）') }}</div></div>
                <div class="upf-pc mine"><div class="lab">{{ t('你的') }}</div><div v-for="(v, i) in r.mine" :key="i" :class="['pv', { chg: r.mineChg.has(v) }]">{{ v }}</div><div v-if="!r.mine.length" class="pv muted">{{ t('（空）') }}</div></div>
                <div class="upf-pc srv"><div class="lab">{{ t('服务器') }}</div><div v-for="(v, i) in r.srv" :key="i" :class="['pv', { chg: r.srvChg.has(v) }]">{{ v }}</div><div v-if="!r.srv.length" class="pv muted">{{ t('（空）') }}</div></div>
              </div>
            </div>
          </template>
        </template>

        <!-- 文本：两边对照 / 我的 / 服务器的 -->
        <template v-else>
          <div class="upf-tabs">
            <Seg :model-value="shownTab" :options="tabOptions" @update:model-value="tab = $event" />
            <span class="upf-at">{{ shownTab === 'pair' ? t("左边是你的改动，右边是服务器的改动") : '' }}</span>
            <Btn v-if="newest" size="xs" @click="viewHistory"><History />{{ t('在历史里看 r{revision}', { revision: newest.revision }) }}</Btn>
          </div>
          <div class="upf-code">
            <div v-if="!detail || detail.phase === 'loading'" class="upf-ld">{{ t('正在读取差异…') }}</div>
            <div v-else-if="detail.phase === 'error'" class="upf-ld">{{ t('没能读到差异。') }}<button type="button" class="pk-link" @click="upf.retryDetail(f)">{{ t('重试') }}</button></div>
            <div v-else-if="shownTab === 'pair'" class="upf-pair">
              <div class="upf-side mine"><div class="lab">{{ t('你的改动') }}<span class="who2">{{ t('还没提交') }}</span></div><UpfLines :diff="detail.local" /></div>
              <div class="upf-side theirs"><div class="lab">{{ newest ? t("r{revision} 的改动", { revision: newest.revision }) : t("服务器的改动") }}<span class="who2">{{ newest?.author }}</span></div><UpfLines :diff="detail.server" /></div>
            </div>
            <UpfLines v-else-if="shownTab === 'local'" :diff="hideLocal ? null : detail.local" :empty="hideLocal ? t('你这里没有可看的改动') : ''" />
            <UpfLines v-else :diff="detail.server" />
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

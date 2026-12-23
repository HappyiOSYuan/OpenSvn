<script setup lang="ts">
import { t, listText, clauses } from "../i18n";
import { ChevronRight, Info, RefreshCw, Search, TriangleAlert, Upload, UserPlus, Users } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import NodeDown from "../components/server/NodeDown.vue";
import PeopleInspector from "../components/server/PeopleInspector.vue";
import Btn from "../components/ui/Btn.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import Seg from "../components/ui/Seg.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { toCommandError } from "../api/svn";
import type { CommandError, RepoAccess } from "../api/types";
import { useNarrow } from "../composables/useNarrow";
import { useNodePage } from "../composables/useNodePage";
import { useBulkUsersStore } from "../stores/bulkUsers";
import { usePeopleStore } from "../stores/people";
import { useServerStore } from "../stores/server";
import { ACCESS, confText, GROUPS, groupOf, scopeText, whoText } from "../utils/peopleText";
import { avHue, avTxt } from "../utils/avatar";

const sv = useServerStore();
const people = usePeopleStore();
const narrow = useNarrow();
const bulk = useBulkUsersStore();

const loadError = ref<CommandError | null>(null);
let loadedNode = "";
async function load(node: string) {
  if (node !== loadedNode) {
    loadedNode = node;
    people.reset();
  }
  loadError.value = null;
  people.staleKinds();
  void people.loadNotes(node);
  void sv.loadAuthz().catch(() => {});
  try {
    await sv.loadUsers();
  } catch (e) {
    loadError.value = toCommandError(e);
  }
}
useNodePage((node) => void load(node));
people.reset();

const users = computed(() => sv.users?.users ?? []);
const notes = computed(() => people.notesOf(sv.nodeId));

// ---- 账号列表 ----
const query = ref("");
const filter = ref<"all" | "on" | "off">("all");
const offCount = computed(() => users.value.filter((u) => u.disabled).length);
const filters = computed(() => [
  { value: "all" as const, label: narrow.value ? t("全部") : t("全部 {n}", { n: users.value.length }), title: t("全部 {n} 个账号", { n: users.value.length }) },
  { value: "on" as const, label: narrow.value ? t("正常") : t("正常 {n}", { n: users.value.length - offCount.value }), title: t("正常 {n} 个账号", { n: users.value.length - offCount.value }) },
  { value: "off" as const, label: narrow.value ? t("停用", { ctx: "state" }) : t("停用 {n}", { n: offCount.value }), title: t("已停用 {n} 个账号", { n: offCount.value }) },
]);
const roster = computed(() => {
  const q = query.value.trim().toLowerCase();
  return users.value.filter((u) => {
    if (filter.value !== "all" && u.disabled !== (filter.value === "off")) return false;
    return !q || [u.name, notes.value.users[u.name] ?? "", ...u.groups].some((t) => t.toLowerCase().includes(q));
  });
});
function clearSearch() {
  query.value = "";
  filter.value = "all";
}
const current = computed(() => users.value.find((u) => u.name === people.selected) ?? null);
// A new list (first load, after disable / delete): keep the account if it is still there, and ask again what it may do.
watch(
  () => sv.users,
  (u) => {
    if (!u) return;
    if (!u.users.some((x) => x.name === people.selected)) people.selected = u.users[0]?.name ?? null;
    void people.loadAccess(people.selected);
  },
  { immediate: true },
);
function pick(name: string) {
  if (people.selected === name) return;
  people.selected = name;
  people.blocked = null;
  selRepo.value = null;
  selPath.value = "/";
  expanded.value = new Set();
  void people.loadAccess(name);
}
watch(
  () => sv.dlg,
  (d) => {
    if (d?.kind === "userCreated") pick(d.cred.name);
  },
);

// ---- 仓库账本 ----
const repoQuery = ref("");
const access = computed(() => (people.shown?.name === people.selected ? people.shown : null));
const rows = computed(() => {
  const q = repoQuery.value.trim().toLowerCase();
  return (access.value?.repos ?? []).filter((r) => !q || r.repo.toLowerCase().includes(q) || (notes.value.repos[r.repo] ?? "").toLowerCase().includes(q));
});
const groups = computed(() => GROUPS.map((g) => ({ ...g, repos: rows.value.filter((r) => groupOf(r) === g.key) })).filter((g) => g.repos.length));
const expanded = ref(new Set<string>());
function toggle(repo: string) {
  const next = new Set(expanded.value);
  if (!next.delete(repo)) next.add(repo);
  expanded.value = next;
}
const selRepo = ref<string | null>(null);
const selPath = ref("/");
function pickRepo(r: RepoAccess, path = "/") {
  selRepo.value = r.repo;
  selPath.value = path;
}
const shownRepo = computed(() => rows.value.find((r) => r.repo === selRepo.value) ?? groups.value[0]?.repos[0] ?? null);
const shownPath = computed(() => (shownRepo.value?.repo === selRepo.value ? selPath.value : "/"));
const who = (r: RepoAccess["source"]) => {
  const names = [...new Set((r?.rules ?? []).map((x) => x.principal))];
  return { list: names.slice(0, 2), more: names.length - 2, all: listText(names.map(whoText)) };
};

// ---- 960：溯源抽屉 ----
const drawer = ref(false);
watch(narrow, (n) => {
  if (!n) drawer.value = false;
});
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && drawer.value && !sv.dlg) drawer.value = false;
}
onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="bar">
    <span class="crumb" @click="$router.push(`/server/${encodeURIComponent(sv.nodeId)}`)">{{ sv.node?.name ?? t('这台电脑') }}</span><span class="crumb-sep">/</span>
    <span class="tile-s"><Users /></span>
    <h1 style="font-size: 16px">{{ t("账号与权限") }}</h1>
    <span v-if="sv.users" class="sub ell hide-min">{{ clauses([t("{n} 个账号（停用 {off}）", { n: users.length, off: offCount }), t("{n} 个仓库", { n: sv.repos.length })]) }}</span>
    <span class="sp" />
    <Btn variant="glass" size="sm" :disabled="!sv.users" @click="bulk.start()"><Upload class="ic sm" />{{ t("批量导入…") }}</Btn>
    <Btn variant="glass" size="sm" :disabled="!sv.users" @click="sv.dlg = { kind: 'groupAdd' }"><Users class="ic sm" />{{ t("新建组") }}</Btn>
    <Btn variant="glass" size="sm" :disabled="!sv.users" @click="sv.dlg = { kind: 'userAdd' }"><UserPlus class="ic sm" />{{ t("新建账号") }}</Btn>
  </div>

  <NodeDown v-if="sv.isRemote && sv.loaded && sv.nodeConn === 'down'" />
  <div v-else-if="loadError" class="sv-scroll">
    <ErrorState :title="t('没能读取账号与权限文件')" :desc="t('无法读取 {node} 上的 conf/passwd 或 conf/authz。', { node: sv.node?.name ?? t('这个节点') })" :detail="loadError.message">
      <Btn variant="primary" @click="load(sv.nodeId)"><RefreshCw class="ic sm inv" />{{ t("重新读取") }}</Btn>
    </ErrorState>
  </div>
  <!-- 读取中 -->
  <div v-else-if="!sv.loaded || !sv.users" class="sv-tab pp-page" aria-busy="true" :aria-label="t('正在读取账号与权限')">
    <div class="paper c-roster"><div class="pp-sk"><Skeleton v-for="i in 10" :key="i" :w="`${60 + (i % 3) * 12}%`" :h="13" /></div></div>
    <div class="paper pp-mid"><div class="pp-sk"><Skeleton v-for="i in 8" :key="i" class="soft" :w="`${50 + (i % 4) * 11}%`" :h="14" /></div></div>
    <div v-if="!narrow" class="paper c-inspector"><div class="pp-sk"><Skeleton w="60%" :h="18" /><Skeleton class="soft" w="100%" :h="42" /><Skeleton class="soft" w="100%" :h="88" /></div></div>
  </div>
  <div v-else-if="!users.length" class="sv-tab pp-page">
    <div class="paper pp-mid">
      <div class="empty-box">
        <div class="empty-ic"><Users /></div>
        <h4>{{ t("这个节点还没有账号") }}</h4>
        <p>{{ t("账号保存在节点的 conf/passwd 中，创建后即可在这里查看每个人在全部仓库的权限并管理备注或停用状态。") }}</p>
        <div style="display: flex; gap: 8px">
          <Btn variant="out" size="sm" @click="bulk.start()"><Upload class="ic sm" />{{ t("批量导入账号…") }}</Btn>
          <Btn variant="primary" size="sm" @click="sv.dlg = { kind: 'userAdd' }"><UserPlus class="ic sm inv" />{{ t("新建第一个账号") }}</Btn>
        </div>
      </div>
    </div>
  </div>
  <div v-else class="sv-tab pp-page">
    <div class="paper c-roster">
      <div class="pp-head">
        <label class="search-box"><Search class="ic" /><input v-model="query" class="input" type="text" spellcheck="false" :placeholder="t('搜索账号、组或备注')" :aria-label="t('搜索账号、组或备注')" /></label>
        <Seg v-model="filter" :options="filters" class="pp-filter" />
      </div>
      <div class="pl-scroll">
        <div v-if="!roster.length" class="empty-box">
          <div class="empty-ic"><Search /></div>
          <h4>{{ t("没有匹配的账号") }}</h4>
          <p>{{ t("换个关键词，或切换上方状态筛选。") }}</p>
          <Btn variant="out" size="sm" @click="clearSearch">{{ t("清空筛选") }}</Btn>
        </div>
        <div v-for="u in roster" :key="u.name" :class="['pu', { cur: u.name === people.selected, disabled: u.disabled }]">
          <div class="pu-r" role="button" tabindex="0" :aria-current="u.name === people.selected" :title="u.name" @click="pick(u.name)" @keydown.enter="pick(u.name)" @keydown.space.prevent="pick(u.name)">
            <span class="sv-av" :style="{ '--ah': avHue(u.name) }">{{ avTxt(u.name) }}</span>
            <span class="pu-t"><b>{{ u.name }}</b><span :title="notes.users[u.name]">{{ notes.users[u.name] || (u.groups.length ? t('{n} 个组', { n: u.groups.length }) : t('不在任何组里')) }}</span></span>
            <span v-if="u.disabled" class="tag sm neu">{{ t("已停用") }}</span>
          </div>
        </div>
      </div>
    </div>

    <div class="paper pp-mid">
      <div class="ph">
        <h3 class="mono ell" :title="current?.name">{{ current?.name }}</h3>
        <span v-if="current?.disabled" class="tag sm mod">{{ t("已停用") }}</span>
        <span v-if="access" class="ct">{{ t("共 {n} 个仓库", { n: rows.length }) }}</span>
        <span class="sp" />
        <label class="search-box pp-repo-q"><Search class="ic" /><input v-model="repoQuery" class="input" type="text" spellcheck="false" :placeholder="t('筛选仓库或备注')" :aria-label="t('筛选仓库或备注')" /></label>
        <Btn v-if="narrow" variant="out" size="sm" @click="drawer = true"><Info class="ic sm" />{{ t("溯源与账号") }}</Btn>
      </div>
      <div v-if="notes.warning" class="note warn pp-warn"><TriangleAlert class="ic" /><span>{{ notes.warning }}</span></div>
      <div class="pp-scroll">
        <div v-if="people.accessError" class="empty-box">
          <div class="empty-ic red"><TriangleAlert /></div>
          <h4>{{ t("没能算出这个账号的权限") }}</h4>
          <p class="selectable">{{ people.accessError.message }}</p>
          <Btn variant="out" size="sm" @click="people.loadAccess(people.selected)"><RefreshCw class="ic sm" />{{ t("重新读取") }}</Btn>
        </div>
        <div v-else-if="!access" class="pp-sk" aria-busy="true"><Skeleton v-for="i in 8" :key="i" class="soft" :w="`${50 + (i % 4) * 11}%`" :h="14" /></div>
        <div v-else-if="!rows.length" class="empty-box">
          <div class="empty-ic"><Search /></div>
          <h4>{{ repoQuery ? t('没有找到匹配的仓库') : t('这个节点还没有仓库') }}</h4>
          <p v-if="repoQuery">{{ t("没有名称或备注包含「{q}」的仓库。", { q: repoQuery }) }}</p>
          <Btn v-if="repoQuery" variant="out" size="sm" @click="repoQuery = ''">{{ t("清空仓库筛选") }}</Btn>
        </div>
        <template v-else>
          <section v-for="g in groups" :key="g.key" :data-group="g.key">
            <div class="c-group-bar">
              <span :class="['perm-badge', g.key === 'none' ? 'no' : g.key === 'conf' ? 'ext' : g.key]">{{ g.label }}</span>
              <span class="ell">{{ g.hint }}</span>
              <span class="grp-ct">{{ t("{n} 个仓库", { n: g.repos.length }) }}</span>
            </div>
            <template v-for="r in g.repos" :key="r.repo">
              <div :class="['c-repo-item', { cur: shownRepo?.repo === r.repo && shownPath === '/' }]" :data-repo="r.repo" @click="pickRepo(r)">
                <div class="c-repo-top">
                  <button v-if="r.paths.length" type="button" :class="['twisty', { open: expanded.has(r.repo) }]" :aria-expanded="expanded.has(r.repo)" :aria-label="expanded.has(r.repo) ? t('收起 {repo} 的子目录', { repo: r.repo }) : t('展开 {repo} 的子目录', { repo: r.repo })" :title="t('展开或收起子目录')" @click.stop="toggle(r.repo)"><ChevronRight class="ic" /></button>
                  <span v-else class="twisty-spacer" aria-hidden="true" />
                  <button type="button" class="repo-name" :title="r.repo" :aria-current="shownRepo?.repo === r.repo && shownPath === '/'">{{ r.repo }}</button>
                  <span v-if="!r.uses_passwd" class="prov-scope" :title="t('这个仓库使用另一个账号文件，这个账号不一定能登录')">{{ t("另一个账号文件") }}</span>
                  <span v-if="r.judged_by === 'server_conf'" class="prov"><span class="perm-badge ext-val">{{ confText(r) }}</span><span class="prov-scope">svnserve.conf</span></span>
                  <span v-else-if="r.source" class="prov" :title="`${who(r.source).all}  ${r.source.section_path}`">
                    <span v-for="p in who(r.source).list" :key="p" :class="['prov-chip', { grp: p.startsWith('@') }]">{{ whoText(p) }}</span>
                    <span v-if="who(r.source).more > 0" class="prov-chip">+{{ who(r.source).more }}</span>
                    <span class="prov-chip path">{{ r.source.section_path }}</span>
                    <span class="prov-scope">{{ scopeText(r.source) }}</span>
                  </span>
                  <span v-else class="prov"><span class="prov-scope">{{ t("没有匹配的规则") }}</span></span>
                  <span v-if="g.key === 'mixed'" :class="['perm-badge', ACCESS[r.access].cls]" :title="t('仓库根目录 / 上的权限')">{{ ACCESS[r.access].label }}</span>
                </div>
                <div v-if="notes.repos[r.repo]" class="c-repo-sub" :title="notes.repos[r.repo]">{{ notes.repos[r.repo] }}</div>
              </div>
              <template v-if="r.paths.length && expanded.has(r.repo)">
                <div v-for="p in r.paths" :key="p.path" :class="['c-sub-row', { cur: shownRepo?.repo === r.repo && shownPath === p.path }]" role="button" tabindex="0" :data-path="p.path" @click="pickRepo(r, p.path)" @keydown.enter="pickRepo(r, p.path)">
                  <div class="c-repo-top">
                    <span class="mono sub-path" :title="p.path">{{ p.path }}</span>
                    <span v-if="p.missing" class="tag sm neu">{{ t("仓库里没有") }}</span>
                    <span v-if="p.source" class="prov" :title="who(p.source).all">
                      <span v-for="n in who(p.source).list" :key="n" :class="['prov-chip', { grp: n.startsWith('@') }]">{{ whoText(n) }}</span>
                      <span v-if="who(p.source).more > 0" class="prov-chip">+{{ who(p.source).more }}</span>
                      <span class="prov-chip path">{{ p.source.section_path }}</span>
                      <span class="prov-scope">{{ scopeText(p.source) }}</span>
                    </span>
                    <span :class="['perm-badge', ACCESS[p.access].cls]">{{ ACCESS[p.access].label }}</span>
                  </div>
                </div>
              </template>
            </template>
          </section>
        </template>
      </div>
    </div>

    <div v-if="narrow && drawer" class="drawer-scrim" @click="drawer = false" />
    <PeopleInspector v-if="current && (!narrow || drawer)" :user="current" :repo="shownRepo" :path="shownPath" :drawer="narrow" @close="drawer = false" />
  </div>
</template>

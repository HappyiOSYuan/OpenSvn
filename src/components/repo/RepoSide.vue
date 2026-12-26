<script setup lang="ts">
import { t } from "../../i18n";
import { ChevronDown, Eye, FolderDown, EyeOff, Database, Link2, Pencil, Plus, Waypoints, Trash2 } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import type { RepoBookmark } from "../../api/types";
import { usePodStore } from "../../stores/pod";
import { useRepoStore } from "../../stores/repo";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";
import { copyText } from "../../utils/clipboard";
import Btn from "../ui/Btn.vue";
import FilesMenu, { type FMenuItem } from "../files/FilesMenu.vue";
import "../../styles/repo.css";

/** 侧栏「仓库」分组（按服务器分组的书签卡，复用工作副本卡的样子）。 */
const repo = useRepoStore();
const route = useRoute();
const router = useRouter();
const ws = useWorkspaceStore();
const pod = usePodStore();
const ui = useUiStore();

const menu = ref<{ x: number; y: number; items: () => FMenuItem[] } | null>(null);
/** Worked out again when the language changes, so the open menu follows it. */
const menuItems = computed(() => (menu.value ? menu.value.items() : []));
const renameVal = ref("");
const showHidden = ref(false);

onMounted(() => void repo.loadBookmarks());

const onRepoPage = computed(() => route.name === "repo");
const hueStyle = (b: RepoBookmark) => {
  const { h, sc } = repo.bmHue(b);
  return { "--wh": String(h), "--wsc": String(sc) };
};
const hiddenList = computed(() => repo.bookmarks.filter((b) => b.hidden));

async function open(b: RepoBookmark) {
  if (repo.renaming === b.id) return;
  if (!onRepoPage.value) await router.push("/repo");
  if (repo.currentId !== b.id) await repo.openBookmark(b.id);
}
function startRename(b: RepoBookmark) {
  renameVal.value = repo.nameOfBm(b);
  repo.renaming = b.id;
  void nextTick(() => {
    const el = document.querySelector<HTMLInputElement>(".wc.bm .wc-n input");
    el?.focus();
    el?.select();
  });
}
/** 检出这个书签的地址（从它打开的位置起）。 */
function checkout(b: RepoBookmark) {
  const path = b.start.replace(/^\/+|\/+$/g, "");
  ui.openCheckout();
  ui.checkout.url = b.start_url || b.url;
  ui.checkout.fixedUrl = true;
  ui.checkout.fromRepo = true;
  const name = path ? path.split("/").pop()! : repo.nameOfBm(b);
  ui.checkout.title = t("检出 {name}", { name });
  ui.checkout.nameHint = path.split("/").pop() === "trunk" || !path ? repo.nameOfBm(b) : name;
}
function menuFor(e: MouseEvent, b: RepoBookmark) {
  e.preventDefault();
  const items = (): FMenuItem[] => [
    { label: t("打开"), run: () => void open(b) },
    { label: t("改名"), icon: Pencil, run: () => startRename(b) },
    { label: t("修改地址…"), icon: Waypoints, run: () => (repo.dlg = { kind: "bm-url", id: b.id }) },
    { label: t("复制地址"), icon: Link2, run: () => void copyText(b.url) },
    { label: t("检出…"), icon: FolderDown, run: () => void checkout(b) },
    { sep: true },
    { label: t("从列表隐藏"), icon: EyeOff, run: () => void repo.hideBookmark(b.id) },
    b.workspaces.length
      ? { label: t("删除书签"), icon: Trash2, danger: true, disabled: true, why: t("工作副本「{name}」用着它，请先从列表隐藏", { name: b.workspaces[0].name }) }
      : { label: t("删除书签"), icon: Trash2, danger: true, run: () => (repo.dlg = { kind: "bm-del", id: b.id }) },
  ];
  menu.value = { x: e.clientX, y: e.clientY, items };
}
const folded = (k: string) => !!repo.folded[k];
void ws;
void pod;
</script>

<template>
  <section class="rb-sec" :aria-label="t('仓库', { ctx: 'heading' })">
    <div class="side-h">
      <span>{{ t('仓库', { ctx: 'heading' }) }}</span>
      <Btn variant="ghost" size="sm" icon :title="t('添加仓库书签')" :aria-label="t('添加仓库书签')" @click="repo.dlg = { kind: 'bm-add' }"><Plus /></Btn>
    </div>
    <div v-if="repo.loaded && !repo.shown.length" class="rb-none">
      {{ hiddenList.length ? t("还没有仓库书签。点右上角「+」添加服务器上的仓库地址，或把隐藏的取回来。") : t("还没有仓库书签。点右上角「+」添加服务器上的仓库地址。") }}
    </div>
    <template v-for="g in repo.groups" :key="g.key">
      <button type="button" :class="['rb-sv', { fold: folded(g.key) }]" :aria-expanded="!folded(g.key)" :title="g.title" @click="repo.setFold(g.key, !folded(g.key))">
        <ChevronDown />
        <span class="mono">{{ g.label }}</span>
        <span class="ct">{{ g.list.length }}</span>
      </button>
      <div :class="['rb-svb', { fold: folded(g.key) }]">
        <div>
          <div
            v-for="b in g.list"
            :key="b.id"
            :class="['wc', 'bm', { cur: onRepoPage && repo.currentId === b.id, new: repo.freshBm === b.id }]"
            :style="hueStyle(b)"
            @contextmenu="menuFor($event, b)"
          >
            <button type="button" class="wc-row" :title="`${repo.nameOfBm(b)}  ${b.url}`" :aria-current="onRepoPage && repo.currentId === b.id" @click="open(b)" @dblclick.stop="startRename(b)">
              <span class="wc-tile"><Database class="ic" /></span>
              <span class="wc-t">
                <div class="wc-n">
                  <input
                    v-if="repo.renaming === b.id"
                    v-model="renameVal"
                    type="text"
                    :aria-label="t('书签名称')"
                    @click.stop
                    @keydown.enter.prevent="repo.renameBookmark(b.id, renameVal)"
                    @keydown.esc.prevent.stop="repo.renaming = null"
                    @blur="repo.renaming === b.id && repo.renameBookmark(b.id, renameVal)"
                  />
                  <template v-else>{{ repo.nameOfBm(b) }}</template>
                </div>
                <div class="wc-b">
                  <span v-if="onRepoPage && repo.currentId === b.id && repo.past" class="past">{{ t('r{rev}（过去）', { rev: repo.rev ?? "" }) }}</span>
                  <template v-else>{{ b.start.replace(/^\/+/, "") ? `/${b.start.replace(/^\/+/, "")}` : "/" }}</template>
                </div>
              </span>
              <Link2 v-if="b.workspaces.length" class="bm-auto" :title="t('来自工作副本「{name}」', { name: b.workspaces[0].name })" />
            </button>
          </div>
        </div>
      </div>
    </template>
    <button v-if="hiddenList.length" type="button" class="rb-sv" style="margin-top: 6px" @click="showHidden = !showHidden">
      <component :is="showHidden ? Eye : EyeOff" /><span>{{ t('已隐藏 {n} 个', { n: hiddenList.length }) }}</span>
    </button>
    <template v-if="showHidden">
      <div v-for="b in hiddenList" :key="b.id" class="rb-sv" style="cursor: default">
        <span class="mono">{{ repo.nameOfBm(b) }}</span>
        <Btn variant="link" size="xs" @click="repo.unhideBookmark(b.id)">{{ t('恢复') }}</Btn>
      </div>
    </template>
    <FilesMenu v-if="menu" :x="menu.x" :y="menu.y" :items="menuItems" @close="menu = null" />
  </section>
</template>

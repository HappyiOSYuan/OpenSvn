<script setup lang="ts">
import { t } from "../../i18n";
import { ChevronRight, Folder, FolderTree } from "lucide-vue-next";
import { computed, onMounted, reactive } from "vue";
import { useBranchStore } from "../../stores/branch";
import { monthDay } from "../../utils/branch";

/**
 * 仓库浏览（branches handoff 2.5）：逐层 svn list，只在展开时请求，结果缓存在对话框里（branch store 的 browse）。
 * 点箭头展开 / 收起，点一行选它。
 */
const props = defineProps<{ root: string; rootLabel?: string }>();
const emit = defineEmits<{ pick: [url: string] }>();
const br = useBranchStore();
const open = reactive<Record<string, boolean>>({});

onMounted(() => void br.listDir(props.root));
function toggle(url: string) {
  open[url] = !open[url];
  if (open[url]) void br.listDir(url);
}
interface Row {
  kind: "dir" | "wait" | "err" | "empty";
  url: string;
  name: string;
  depth: number;
  meta?: string;
  text?: string;
}
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const walk = (url: string, depth: number) => {
    if (br.browse.loading[url] && !br.browse.cache[url]) out.push({ kind: "wait", url, name: "", depth, text: t("正在读取…") });
    else if (br.browse.errors[url]) out.push({ kind: "err", url, name: "", depth, text: br.browse.errors[url].split("\n")[0] });
    for (const e of br.browse.cache[url] ?? []) {
      out.push({ kind: "dir", url: e.url, name: e.name, depth, meta: `${e.author}  ${monthDay(e.date)}` });
      if (open[e.url]) walk(e.url, depth + 1);
    }
    if (br.browse.cache[url] && !br.browse.cache[url].length && depth > 0) out.push({ kind: "empty", url, name: "", depth, text: t("没有子目录") });
  };
  walk(props.root, 0);
  return out;
});
const rootName = computed(() => props.rootLabel ?? props.root.split("/").slice(-1)[0] ?? props.root);
</script>

<template>
  <div class="rb" role="tree" :aria-label="t('仓库里的目录')">
    <button type="button" class="rbp-r" role="treeitem" @click="emit('pick', root)">
      <FolderTree class="ic" /><span class="mono ell">{{ rootName }}</span><span class="rb-m ui">{{ t('这一层') }}</span>
    </button>
    <template v-for="r in rows" :key="r.kind + r.url">
      <div v-if="r.kind !== 'dir'" :class="['rb-state', { err: r.kind === 'err' }]" :style="{ paddingLeft: 12 + (r.depth + 1) * 16 + 'px' }">{{ r.text }}</div>
      <div v-else class="rbp-r" role="treeitem" :aria-expanded="!!open[r.url]" :style="{ paddingLeft: 4 + r.depth * 16 + 'px' }" tabindex="0" @click="emit('pick', r.url)" @keydown.enter.stop.prevent="emit('pick', r.url)" @keydown.right.prevent="!open[r.url] && toggle(r.url)" @keydown.left.prevent="open[r.url] && toggle(r.url)">
        <span class="chev-b" @click.stop="toggle(r.url)"><ChevronRight :class="['ic', 'chev', { open: open[r.url] }]" /></span>
        <Folder class="ic" /><span class="mono ell">{{ r.name }}</span><span class="rb-m">{{ r.meta }}</span>
      </div>
    </template>
  </div>
</template>

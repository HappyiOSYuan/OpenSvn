<script setup lang="ts">
import { ChevronRight, Database, Folder, LoaderCircle } from "lucide-vue-next";
import { computed, onMounted, reactive, watch } from "vue";
import { repoAdminTree } from "../../api/server";
import { toCommandError } from "../../api/svn";
import type { AdminTreeEntry } from "../../api/types";

/** 仓库目录树：一次只读一层（svnlook tree），点开才读下一层；点一行选中那个目录。 */
const props = defineProps<{ node: string; repo: string; modelValue: string }>();
const emit = defineEmits<{ "update:modelValue": [path: string] }>();

interface Slot { kids: AdminTreeEntry[]; loaded: boolean; busy: boolean; open: boolean; error: string }
const slots = reactive<Record<string, Slot>>({});
const slot = (p: string): Slot => (slots[p] ??= { kids: [], loaded: false, busy: false, open: false, error: "" });

async function load(p: string) {
  const s = slot(p);
  if (s.loaded || s.busy) return;
  s.busy = true;
  s.error = "";
  try {
    s.kids = await repoAdminTree(props.node, props.repo, p);
    s.loaded = true;
  } catch (e) {
    s.error = toCommandError(e).message.split("\n")[0];
  } finally {
    s.busy = false;
  }
}
async function toggle(p: string) {
  const s = slot(p);
  s.open = !s.open;
  if (s.open) await load(p);
}
function reset() {
  for (const k of Object.keys(slots)) delete slots[k];
  slot("/").open = true;
  void load("/");
}
onMounted(reset);
watch(() => props.repo, reset);

interface Row { path: string; name: string; depth: number; open: boolean; busy: boolean; leaf: boolean }
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const walk = (p: string, depth: number) => {
    for (const k of slot(p).kids) {
      const s = slot(k.path);
      out.push({ path: k.path, name: k.name, depth, open: s.open, busy: s.busy, leaf: s.loaded && !s.kids.length });
      if (s.open) walk(k.path, depth + 1);
    }
  };
  walk("/", 0);
  return out;
});
const root = computed(() => slot("/"));
</script>

<template>
  <div class="ptree" role="tree">
    <div :class="['pt-r', { on: modelValue === '/' }]" role="treeitem" tabindex="0" @click="emit('update:modelValue', '/')" @keydown.enter.prevent="emit('update:modelValue', '/')"><span class="pt-tw" /><Database class="ic sm" /><span class="mono">/</span></div>
    <div v-for="r in rows" :key="r.path" :class="['pt-r', { on: modelValue === r.path }]" role="treeitem" tabindex="0" :style="{ paddingLeft: `${8 + (r.depth + 1) * 16}px` }" @click="emit('update:modelValue', r.path)" @keydown.enter.prevent="emit('update:modelValue', r.path)">
      <span :class="['pt-tw', { leaf: r.leaf }]" role="button" :aria-label="r.open ? '收起' : '展开'" @click.stop="toggle(r.path)"><LoaderCircle v-if="r.busy" class="spin" /><ChevronRight v-else :class="{ open: r.open }" /></span>
      <Folder class="ic sm" /><span class="mono">{{ r.name }}</span>
    </div>
    <div v-if="root.busy && !rows.length" class="pt-n">正在读取目录…</div>
    <div v-else-if="root.error" class="pt-n err">{{ root.error }}</div>
    <div v-else-if="root.loaded && !rows.length" class="pt-n">仓库里还没有目录，可以直接输入路径。</div>
  </div>
</template>

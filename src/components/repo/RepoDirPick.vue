<script setup lang="ts">
import { t } from "../../i18n";
import { ChevronRight, Database, Folder } from "lucide-vue-next";
import { computed, onMounted, reactive } from "vue";
import { runWithAuth } from "../../api/runWithAuth";
import { repoListAt } from "../../api/svn";
import type { RepoEntry } from "../../api/types";
import { useRepoStore } from "../../stores/repo";
import { joinPath, nameOf } from "../../utils/files";
import { ancestorsFrom, byDirsFirst } from "../../utils/repo";

/** 对话框里选服务器上的目录：从根开始，按需展开（读最新版本）。`blocked` 里的目录和它们的子目录不能选。 */
const props = defineProps<{ blocked?: string[]; home?: string }>();
const model = defineModel<string>({ required: true });
const repo = useRepoStore();

const kids = reactive<Record<string, { phase: "loading" | "ready" | "error"; dirs: RepoEntry[] }>>({});
const open = reactive<Record<string, true>>({ "": true });

async function load(p: string) {
  if (kids[p]) return;
  kids[p] = { phase: "loading", dirs: [] };
  try {
    const list = await runWithAuth((c) => repoListAt(repo.urlFor(p), null, c));
    kids[p] = { phase: "ready", dirs: byDirsFirst(list).filter((e) => e.kind === "dir") };
  } catch {
    kids[p] = { phase: "error", dirs: [] };
  }
}
async function toggle(p: string) {
  if (open[p]) delete open[p];
  else {
    open[p] = true;
    await load(p);
  }
}
onMounted(async () => {
  await load("");
  for (const a of ancestorsFrom(model.value)) {
    open[a] = true;
    await load(a);
  }
});
const blockedBy = (p: string) => (props.blocked ?? []).some((s) => p === s || p.startsWith(`${s}/`));

interface R {
  path: string;
  depth: number;
  has: boolean;
  open: boolean;
  loading: boolean;
}
const rows = computed<R[]>(() => {
  const out: R[] = [];
  const walk = (p: string, depth: number) => {
    const k = kids[p];
    if (!k) return;
    for (const e of k.dirs) {
      const cp = joinPath(p, e.name);
      out.push({ path: cp, depth, has: true, open: !!open[cp], loading: kids[cp]?.phase === "loading" });
      if (open[cp]) walk(cp, depth + 1);
    }
  };
  walk("", 0);
  return out;
});
</script>

<template>
  <div class="dpick-rb" role="tree" :aria-label="t('选择目录')">
    <div class="dr">
      <button type="button" :class="['dp', { on: model === '' }]" :disabled="blockedBy('')" @click="model = ''"><Database />{{ t('仓库根目录') }}</button>
    </div>
    <div v-for="r in rows" :key="r.path" class="dr" :style="{ paddingLeft: `${r.depth * 16}px` }" role="treeitem" :aria-expanded="r.open">
      <button type="button" :class="['tg', { open: r.open }]" tabindex="-1" :aria-label="r.open ? t('收起') : t('展开')" @click="toggle(r.path)"><ChevronRight /></button>
      <button type="button" :class="['dp', { on: model === r.path }]" :disabled="blockedBy(r.path)" @click="model = r.path">
        <Folder />{{ nameOf(r.path) }}<span v-if="home === r.path" class="here">{{ t('现在在这里') }}</span>
      </button>
    </div>
    <div v-if="kids['']?.phase === 'loading'" class="none">{{ t('正在读取…') }}</div>
    <div v-else-if="kids['']?.phase === 'error'" class="none">{{ t('没能读取目录') }}</div>
  </div>
</template>

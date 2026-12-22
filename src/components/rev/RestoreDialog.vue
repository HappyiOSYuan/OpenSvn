<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, CircleCheck, FileClock, Info, RefreshCw, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useRestoreStore } from "../../stores/restore";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/aftercommit.css";

/** 恢复到某个版本的确认框（after-commit handoff 3.2、3.3，520 宽）：普通、有本地改动、之后改过名、之后被删除、整个目录。 */
const rs = useRestoreStore();
const d = rs.dlg;

const title = computed(() => {
  if (rs.deleted) return t("恢复 {name}？", { name: rs.name });
  return t("把 {name} 恢复成 r{rev} 的样子？", { name: rs.name, rev: d.revision ?? "" });
});
const desc = computed(() => {
  const o = d.opts;
  if (rs.deleted && o) return o.changed_author ? t("这个文件在 r{rev} 被删除了（{author}：{message}）。恢复后它作为新增文件回到原来的位置，并保留之前的历史。", { rev: o.changed_rev ?? "", author: o.changed_author, message: (o.changed_message ?? "").split("\n")[0] }) : t("这个文件在 r{rev} 被删除了。恢复后它作为新增文件回到原来的位置，并保留之前的历史。", { rev: o.changed_rev ?? "" });
  if (rs.renamed && o) return t("这个文件在 r{rev} 改名为 {name}。选一下恢复到哪个文件。", { rev: o.changed_rev ?? "", name: (o.current_path ?? "").split("/").pop() ?? "" });
  if (rs.isDir) return t("用那个版本的内容覆盖工作副本里的这个目录：改过的文件改回去，新增的删掉，删掉的加回来。结果是本地改动，检查过再提交。");
  return t("用那个版本的内容覆盖工作副本里的这个文件。结果是本地改动，检查过再提交。");
});
const nowText = computed(() => {
  const r = rs.wcRev ? `r${rs.wcRev}` : "";
  if (rs.deleted) return t("{r}，文件不存在", { r });
  if (rs.local) return t("{r}，有本地改动", { r });
  return r;
});
const dirBlocked = computed(() => rs.isDir && rs.local);
const fileLocal = computed(() => rs.local && !rs.isDir);
const confirmLabel = computed(() => (rs.deleted ? t("恢复这个文件") : rs.isDir ? t("恢复这个目录") : fileLocal.value ? t("覆盖并恢复") : t("恢复")));
const dirRows = computed(() =>
  d.dirFiles.map((f) => ({ path: f.path, why: f.item === "added" ? t("r{rev} 时还没有，删除", { rev: d.revision ?? "" }) : f.item === "deleted" ? t("r{rev} 时有，加回来", { rev: d.revision ?? "" }) : t("改回 r{rev} 的样子", { rev: d.revision ?? "" }), badge: f.item === "added" ? "D" : f.item === "deleted" ? "A" : "M" })),
);
const canRun = computed(() => d.phase === "ready" && !rs.unavailable && !dirBlocked.value && !d.busy);
const curName = computed(() => (d.opts?.current_path ?? "").split("/").pop() ?? "");
</script>

<template>
  <Dialog :open="d.open" :title="title" :width="520" :icon="FileClock" :danger="fileLocal" @close="rs.close()">
    <div class="rs-dlg">
      <template v-if="d.phase === 'loading'">
        <Skeleton :w="`80%`" :h="12" />
        <div class="rs-sk" aria-hidden="true"><Skeleton :w="`60%`" :h="11" /><Skeleton :w="`40%`" :h="11" /></div>
      </template>
      <div v-else-if="d.phase === 'error'" class="note red" role="alert">
        <CircleAlert class="ic" /><span>{{ t("没能读取这个文件在 r{rev} 的情况。", { rev: d.revision ?? "" }) }}<span class="mono selectable raw-in">{{ d.error }}</span></span>
      </div>
      <template v-else>
        <p class="dlg-desc" style="margin: 0">{{ desc }}</p>
        <dl class="rs-kv">
          <div><dt>{{ rs.isDir ? t('目录') : t('文件') }}</dt><dd class="mono ell" :title="d.target">{{ d.target }}</dd></div>
          <div><dt>{{ t("恢复成") }}</dt><dd>r{{ d.revision }}<template v-if="d.who">　{{ d.who }}</template></dd></div>
          <div><dt>{{ t("现在") }}</dt><dd>{{ nowText }}</dd></div>
        </dl>

        <div v-if="rs.renamed" class="ac-opts" role="radiogroup" :aria-label="t('恢复到哪个文件')">
          <button type="button" :class="['ac-opt', { on: d.mode === 'current' }]" role="radio" :aria-checked="d.mode === 'current'" @click="d.mode = 'current'">
            <span class="rd" /><span><b>{{ t("恢复到现在的文件 {name}", { name: curName }) }}</b><span>{{ t("内容换成 r{rev} 的 {name}，文件名不变。推荐", { rev: d.revision ?? "", name: rs.name }) }}</span></span>
          </button>
          <button type="button" :class="['ac-opt', { on: d.mode === 'original' }]" role="radio" :aria-checked="d.mode === 'original'" @click="d.mode = 'original'">
            <span class="rd" /><span><b>{{ t("按原来的名字加回 {name}", { name: rs.name }) }}</b><span>{{ t("作为新增文件加回来（带历史），{name} 不动", { name: curName }) }}</span></span>
          </button>
        </div>

        <div v-if="rs.unavailable" class="note red" role="alert"><CircleAlert class="ic" /><span>{{ rs.unavailable }}</span></div>
        <div v-else-if="dirBlocked" class="blk" role="alert">
          <span class="bi"><CircleAlert /></span>
          <div><h5>{{ t("这个目录有本地改动") }}</h5><p>{{ t("恢复的结果会和这些改动混在一起，出了问题分不开。先提交或贮藏，冲突要先解决。") }}</p></div>
        </div>
        <div v-else-if="fileLocal" class="note warn"><TriangleAlert class="ic" /><span>{{ rs.localStat ? t("这个文件有本地改动（+{added} −{removed}），会被覆盖。时光机会先存一份，可以退回到操作之前。", { added: rs.localStat.added, removed: rs.localStat.removed }) : t("这个文件有本地改动，会被覆盖。时光机会先存一份，可以退回到操作之前。") }}</span></div>

        <template v-if="rs.showPreview">
          <div v-if="d.diffPhase === 'loading'" class="ac-pv" aria-hidden="true"><Skeleton :w="`70%`" :h="10" /></div>
          <template v-else-if="rs.stat">
            <div class="rs-st"><span>{{ t("和现在相比") }}</span><span class="tag add sm">+{{ rs.stat.added }}</span><span class="tag conf sm">−{{ rs.stat.removed }}</span></div>
            <div v-if="rs.preview.length" class="ac-pv mono" :aria-label="t('恢复后会变成这样')">
              <div v-for="(l, i) in rs.preview" :key="i" :class="['ac-ln', l.kind]"><span class="sg">{{ l.kind === "add" ? "+" : "−" }}</span><span class="ln-tx">{{ l.text }}</span></div>
            </div>
          </template>
        </template>

        <template v-if="rs.isDir && !rs.unavailable && !dirBlocked">
          <div class="mg-sec" style="margin-top: 2px">{{ t("会改动的文件（svn merge --dry-run）") }}<span class="ct">{{ d.diffPhase === "ready" ? t("{n} 个", { n: dirRows.length }) : "" }}</span></div>
          <div v-if="d.diffPhase === 'loading'" class="dry" aria-hidden="true"><div v-for="i in 3" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[60, 72, 52][i - 1]}%`" /></div></div>
          <div v-else class="dry">
            <div v-for="f in dirRows" :key="f.path" class="fr">
              <span :class="['badge', f.badge]">{{ f.badge }}</span>
              <span class="ell mono">{{ f.path.split("/").pop() }}</span>
              <span class="rv-dir ell mono">{{ f.path.includes("/") ? f.path.slice(0, f.path.lastIndexOf("/")) : "" }}</span>
              <span class="why2">{{ f.why }}</span>
            </div>
            <div v-if="!dirRows.length" class="fr"><span class="why2" style="margin: 0">{{ t("这个目录和 r{rev} 没有差别", { rev: d.revision ?? "" }) }}</span></div>
          </div>
          <div v-if="!dirBlocked" class="mg-pass">
            <span class="pc"><CircleCheck />{{ t("这个目录没有本地改动") }}</span>
            <span class="pc"><CircleCheck />{{ t("都在 r{rev}", { rev: rs.wcRev ?? "" }) }}</span>
          </div>
        </template>

        <div v-if="rs.command" class="mg-cmd"><span>{{ t("将执行") }}</span><span class="mono">{{ rs.command }}</span></div>
        <div class="note info"><Info class="ic" /><span>{{ t("恢复前时光机会先存一份，可以退回到操作之前。") }}</span></div>
      </template>
    </div>
    <template #footer>
      <Btn variant="out" :disabled="d.busy" @click="rs.close()">{{ t("取消") }}</Btn>
      <Btn v-if="d.phase === 'error'" variant="primary" @click="rs.open(d.target, d.revision, d.who)"><RefreshCw class="ic sm inv" />{{ t("重试") }}</Btn>
      <Btn v-else :variant="fileLocal ? 'red' : 'primary'" :loading="d.busy" :disabled="!canRun" @click="rs.run()">{{ confirmLabel }}</Btn>
    </template>
  </Dialog>
</template>

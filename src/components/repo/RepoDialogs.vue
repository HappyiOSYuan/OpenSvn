<script setup lang="ts">
import { t, listText } from "../../i18n";
import RejectCard from "../branch/RejectCard.vue";
import { copyText } from "../../utils/clipboard";
import { usePodStore } from "../../stores/pod";
import { ChevronRight, CircleAlert, CopyPlus, FileDown, Folder, FolderInput, FolderTree, GitBranchPlus, Link2, Lock, LockOpen, Trash2 } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { appPath, openDialog as pickFolder } from "../../api/bridge";
import { useRepoStore, type Dlg } from "../../stores/repo";
import { checkName, nameOf, parentOf } from "../../utils/files";
import { bytesText, copyMessage, fileIcon, firstLine, isBranchLayer, joinRepoPath, shortDir } from "../../utils/repo";
import { faultText, reasonText } from "../../utils/hookReject";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import RepoDirPick from "./RepoDirPick.vue";
import "../../styles/repo.css";

const repo = useRepoStore();
const router = useRouter();
const d = computed(() => repo.dlg);
const close = () => repo.closeDialog();
function as<K extends Dlg["kind"]>(k: K) {
  return d.value?.kind === k ? (d.value as Extract<Dlg, { kind: K }>) : null;
}
const sep = () => (navigator.userAgent.includes("Windows") ? "\\" : "/");

// ---------- change a bookmark's address ----------
const bmu = computed(() => repo.bookmarks.find((b) => b.id === as("bm-url")?.id) ?? null);
const bmuUrl = ref("");
const bmuErr = ref("");
const bmuBusy = ref(false);
watch(
  () => as("bm-url")?.id,
  () => {
    bmuUrl.value = bmu.value?.url ?? "";
    bmuErr.value = "";
  },
);
async function saveBmUrl() {
  const b = bmu.value;
  const url = bmuUrl.value.trim().replace(/\/+$/, "");
  if (!b || bmuBusy.value) return;
  if (!/^(https?|svn|svn\+ssh|file):\/\//i.test(url)) {
    bmuErr.value = t("地址要以 https://、http://、svn:// 或 svn+ssh:// 开头");
    return;
  }
  if (url === b.url) return close();
  bmuBusy.value = true;
  bmuErr.value = "";
  try {
    await repo.setBookmarkUrl(b.id, url);
    close();
  } catch (e) {
    const err = e as { kind?: string; message?: string };
    bmuErr.value = err.kind === "not_found" ? t("服务器上没有这个地址。检查一下有没有拼错") : firstLine(err.message ?? t("没能连上这个地址"));
  } finally {
    bmuBusy.value = false;
  }
}

// ---------- add bookmark ----------
const bmUrl = ref("");
const bmName = ref("");
const bmErr = ref("");
const bmBusy = ref(false);
async function addBm() {
  const url = bmUrl.value.trim();
  if (!url) {
    bmErr.value = t("填服务器上的仓库地址，例如 https://svn.example.com/repos/project");
    return;
  }
  if (!/^(https?|svn|svn\+ssh|file):\/\//i.test(url)) {
    bmErr.value = t("地址要以 https://、http://、svn:// 或 svn+ssh:// 开头");
    return;
  }
  bmBusy.value = true;
  bmErr.value = "";
  try {
    await repo.checkAddress(url);
    const b = await repo.addBookmark(url, bmName.value.trim());
    close();
    if (b) {
      if (router.currentRoute.value.name !== "repo") await router.push("/repo");
      await repo.openBookmark(b.id);
    }
  } catch (e) {
    const err = e as { kind?: string; message?: string };
    bmErr.value = err.kind === "not_found" ? t("服务器上没有这个地址。检查一下有没有拼错") : firstLine(err.message ?? t("没能连上这个地址"));
  } finally {
    bmBusy.value = false;
  }
}

// An address handed over from elsewhere (the remote node form).
watch(
  () => as("bm-add")?.url,
  (url) => {
    if (url) bmUrl.value = url;
  },
  { immediate: true },
);

// ---------- delete bookmark ----------
const bmDel = computed(() => (as("bm-del") ? repo.bookmarks.find((x) => x.id === as("bm-del")!.id) : null));

// ---------- delete ----------
const delMsg = ref("");
const delPaths = computed(() => as("delete")?.paths ?? []);
watch(
  () => as("delete"),
  (v) => {
    if (v) delMsg.value = v.paths.length === 1 ? t("删除 {n}", { n: nameOf(v.paths[0]) }) : t("删除 {n} 项", { n: v.paths.length });
  },
  { immediate: true },
);
const delAll = computed(() => delPaths.value.map((p) => ({ p, e: repo.entryAt(p) })));
function submitDelete() {
  if (!delMsg.value.trim()) return;
  void repo.doDelete(delPaths.value, delMsg.value.trim());
}

// ---------- move / copy ----------
const mvDest = ref("");
const mvMsg = ref("");
const mvTouched = ref(false);
const mv = computed(() => as("move"));
watch(
  mv,
  (v) => {
    if (!v) return;
    mvDest.value = v.dest ?? parentOf(v.paths[0]);
    mvTouched.value = false;
  },
  { immediate: true },
);
const mvDefault = computed(() => {
  const v = mv.value;
  if (!v) return "";
  
  const what = v.paths.length === 1 ? nameOf(v.paths[0]) : t("{n} 项", { n: v.paths.length });
  const dest = mvDest.value ? nameOf(mvDest.value) : t("根目录");
  return v.copy ? t("复制 {what} 到 {dest}", { what, dest }) : t("移动 {what} 到 {dest}", { what, dest });
});
watch([mvDefault], () => {
  if (!mvTouched.value) mvMsg.value = mvDefault.value;
}, { immediate: true });
const mvSame = computed(() => !!mv.value && !mv.value.copy && mv.value.paths.every((p) => parentOf(p) === mvDest.value));
const mvClash = computed(() => {
  const v = mv.value;
  if (!v) return "";
  const list = repo.dirs[mvDest.value]?.items;
  if (!list) return "";
  const hit = v.paths.map(nameOf).find((n) => list.some((e) => e.name === n));
  return hit && !(v.copy === false && parentOf(v.paths[0]) === mvDest.value) ? t("{dir}里已经有叫 {name} 的项", { dir: mvDest.value ? nameOf(mvDest.value) : t("根目录"), name: hit }) : "";
});
function submitMove() {
  const v = mv.value;
  if (!v || !mvMsg.value.trim() || mvSame.value) return;
  void repo.doMove(v.paths, mvDest.value, mvMsg.value.trim(), v.copy);
}

// ---------- copy / branch / tag ----------
const cpKind = ref<"copy" | "branch" | "tag">("copy");
const cpDir = ref("");
const cpName = ref("");
const cpMsg = ref("");
const cpTouched = ref(false);
const cpPick = ref(false);
const cpErr = ref("");
const cp = computed(() => as("copy"));
const layerBase = (p: string) => {
  const m = p.match(/^(.*?)(?:trunk|branches\/[^/]+|tags\/[^/]+)$/);
  return m ? m[1].replace(/\/$/, "") : "";
};
const layerOk = computed(() => !!cp.value && isBranchLayer(cp.value.path));
function seedCopy() {
  const v = cp.value;
  if (!v) return;
  cpKind.value = v.as;
  cpPick.value = false;
  cpErr.value = "";
  cpTouched.value = false;
  applyKind(v.as);
}
function applyKind(k: "copy" | "branch" | "tag") {
  const v = cp.value;
  if (!v) return;
  cpKind.value = k;
  const base = layerBase(v.path);
  if (k === "copy") {
    cpDir.value = parentOf(v.path);
    const n = nameOf(v.path);
    const dot = n.lastIndexOf(".");
    cpName.value = repo.dirs[parentOf(v.path)]?.items.find((e) => e.name === n)?.kind === "dir" || dot < 1 ? `${n}-copy` : `${n.slice(0, dot)}-copy${n.slice(dot)}`;
  } else {
    cpDir.value = joinRepoPath(base, k === "branch" ? "branches" : "tags");
    cpName.value = "";
  }
}
watch(cp, seedCopy, { immediate: true });
watch([cpKind, cpName, cpDir], () => {
  const v = cp.value;
  if (v && !cpTouched.value) cpMsg.value = copyMessage(cpKind.value, cpName.value || "…", nameOf(v.path));
}, { immediate: true });
const cpCheck = computed(() => {
  const nm = cpName.value.trim();
  if (!nm) return { ok: false, text: "" };
  const c = checkName(nm, "", repo.dirs[cpDir.value]?.items.map((e) => e.name) ?? []);
  return { ok: c.kind !== "error", text: c.kind === "error" ? c.text : "" };
});
const cpTo = computed(() => joinRepoPath(cpDir.value, cpName.value.trim()));
const cpRev = computed(() => repo.rev ?? repo.head);
function submitCopy() {
  const v = cp.value;
  if (!v || !cpCheck.value.ok || !cpMsg.value.trim()) {
    if (!cpName.value.trim()) cpErr.value = t("给新的名称");
    return;
  }
  void repo.doCopy({ path: v.path, as: cpKind.value, dir: cpDir.value, name: cpName.value.trim(), msg: cpMsg.value.trim() });
}

// ---------- import ----------
const imName = ref("");
const imMsg = ref("");
const imNoIgnore = ref(false);
const imIgn = ref(false);
const imTouched = ref(false);
const im = computed(() => as("import"));
const folderName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? "";
watch(
  im,
  (v) => {
    if (!v) return;
    imName.value = folderName(v.local ?? "");
    imTouched.value = false;
    imNoIgnore.value = false;
    imIgn.value = false;
    if (v.local) void repo.previewImport(v.local, false);
  },
  { immediate: true },
);
watch(imNoIgnore, (n) => im.value?.local && void repo.previewImport(im.value.local, n));
watch(imName, () => {
  if (!imTouched.value) imMsg.value = t("导入 {n}", { n: imName.value || "…" });
}, { immediate: true });
const imCheck = computed(() => {
  const v = im.value;
  if (!v) return { ok: false, text: "" };
  const c = checkName(imName.value.trim(), "", repo.dirs[v.dest]?.items.map((e) => e.name) ?? []);
  return { ok: c.kind !== "error", text: c.kind === "error" ? c.text : "" };
});
const imPre = computed(() => repo.importPreview);
async function imChange() {
  const r = await pickFolder({ directory: true, title: t("选择要导入的文件夹") }).catch(() => null);
  const p = Array.isArray(r) ? r[0] : r;
  if (!p || !d.value || d.value.kind !== "import") return;
  d.value.local = p;
  imName.value = folderName(p);
  void repo.previewImport(p, imNoIgnore.value);
}
function submitImport() {
  const v = im.value;
  if (!v?.local || !imCheck.value.ok || !imMsg.value.trim() || !imPre.value.data) return;
  void repo.doImport({ local: v.local, dest: v.dest, name: imName.value.trim(), msg: imMsg.value.trim(), noIgnore: imNoIgnore.value, files: imPre.value.data.files });
}

// ---------- export ----------
const ex = computed(() => as("export"));
const exRevMode = ref<"head" | "rev">("head");
const exRev = ref("");
const exDest = ref("");
const exExt = ref(false);
const exErr = ref("");
watch(
  ex,
  async (v) => {
    if (!v) return;
    exRevMode.value = v.rev ? "rev" : "head";
    exRev.value = v.rev ? String(v.rev) : "";
    exExt.value = false;
    exErr.value = "";
    const base = (await appPath("desktop")) || (await appPath("home"));
    exDest.value = base ? `${base}${sep()}${v.name}` : v.name;
  },
  { immediate: true },
);
async function exPick() {
  const r = await pickFolder({ directory: true, title: t("选择导出到哪个文件夹") }).catch(() => null);
  const p = Array.isArray(r) ? r[0] : r;
  if (p && ex.value) exDest.value = `${p.replace(/[\\/]$/, "")}${sep()}${ex.value.name}`;
}
function submitExport() {
  const v = ex.value;
  if (!v) return;
  let rev: number | null = null;
  if (exRevMode.value === "rev") {
    if (!/^\d+$/.test(exRev.value.trim())) {
      exErr.value = t("版本号是一个数字");
      return;
    }
    rev = Number(exRev.value.trim());
    if (repo.head && rev > repo.head) {
      exErr.value = t("版本 {rev} 还不存在，最新是 r{head}", { rev, head: repo.head });
      return;
    }
  }
  if (!exDest.value.trim()) {
    exErr.value = t("选一个位置");
    return;
  }
  void repo.doExport({ url: v.url, rev, dest: exDest.value.trim(), ignoreExternals: exExt.value, file: v.file, name: v.name });
}

// ---------- lock / break ----------
const lkComment = ref("");
watch(() => as("lock"), () => (lkComment.value = ""));
const brk = computed(() => as("break"));

// ---------- rejection ----------
const rej = computed(() => repo.rejection);
const pod = usePodStore();
const adminNote = computed(() => {
  const r = rej.value;
  if (!r) return "";
  const lines = [t("我的操作被服务器拒绝了，请帮忙看一下。")];
  if (repo.current?.url) lines.push(t("仓库：{url}", { url: repo.current.url }));
  lines.push(t("操作：{what}", { what: r.what }), t("位置：{target}", { target: r.target }), r.kind === "authz" ? t("被拒原因：没有 {target} 的写权限（authz）", { target: r.target }) : t("被拒原因：{reason}", { reason: r.fault ? faultText(r.fault) : reasonText(r.hookName) }));
  if (r.user) lines.push(t("提交人：{user}", { user: r.user }));
  return lines.join("\n");
});
async function copyAdmin() {
  await copyText(adminNote.value);
  close();
  pod.result({ wcPath: null, tone: "ok", ttl: 6000, title: () => t("已复制给管理员的说明"), sub: () => t("可以直接粘贴到聊天或邮件里") });
}
function retry() {
  const r = rej.value;
  close();
  r?.retry?.();
}
const kb = (e: KeyboardEvent, f: () => void) => {
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) (e.preventDefault(), f());
};
void FileDown;
</script>

<template>
  <!-- 添加书签 -->
  <Dialog v-if="as('bm-add')" :open="true" :title="t('添加仓库')" :icon="FolderTree" :width="520" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('填服务器上的仓库地址。不用先检出，就能看目录、预览文件和历史。') }}</p>
      <div class="fld">
        <label for="bm-url">{{ t('地址') }}</label>
        <div>
          <input id="bm-url" v-model="bmUrl" :class="['inp', 'mono', { err: !!bmErr }]" data-autofocus type="text" placeholder="https://svn.example.com/repos/project" spellcheck="false" style="font: 12.5px var(--mono)" @input="bmErr = ''" @keydown.enter.prevent="addBm" />
          <div v-if="bmErr" class="fh" style="color: var(--c-conf)">{{ bmErr }}</div>
          <div v-else class="fh">{{ t('可以直接粘贴 trunk 或某个子目录的地址，书签会从那里打开') }}</div>
        </div>
      </div>
      <div class="fld">
        <label for="bm-name">{{ t('名称') }}</label>
        <div><input id="bm-name" v-model="bmName" class="inp" type="text" :placeholder="t('可不填，默认用仓库名')" @keydown.enter.prevent="addBm" /></div>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :loading="bmBusy" @click="addBm">{{ t('添加') }}</Btn>
    </template>
  </Dialog>

  <!-- 修改书签的地址 -->
  <Dialog v-if="as('bm-url') && bmu" :open="true" :title="t('修改地址')" :icon="FolderTree" :width="520" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('填 {name} 的新地址。连上并确认是同一个仓库后才会保存。', { name: repo.nameOfBm(bmu) }) }}</p>
      <div class="fld">
        <label for="bmu-url">{{ t('地址') }}</label>
        <div>
          <input id="bmu-url" v-model="bmuUrl" :class="['inp', 'mono', { err: !!bmuErr }]" data-autofocus type="text" spellcheck="false" style="font: 12.5px var(--mono)" @input="bmuErr = ''" @keydown.enter.prevent="saveBmUrl" />
          <div v-if="bmuErr" class="fh" style="color: var(--c-conf)">{{ bmuErr }}</div>
        </div>
      </div>
      <div v-if="bmu.workspaces.length" class="note warn"><CircleAlert class="ic" /><span>{{ t('工作副本「{name}」在用这个仓库。这里只改书签，工作副本的地址要另外改（在工作副本上右键「修改服务器地址…」）。', { name: bmu.workspaces[0].name }) }}</span></div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :loading="bmuBusy" @click="saveBmUrl">{{ bmuBusy ? t('正在确认…') : t('保存') }}</Btn>
    </template>
  </Dialog>

  <!-- 删除书签 -->
  <Dialog v-if="as('bm-del') && bmDel" :open="true" :title="t('删除这个书签？')" :icon="Trash2" danger :width="440" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('只删书签，服务器上的仓库不变。想再看的时候重新添加就行。') }}</p>
      <div class="it-list"><div class="it"><FolderTree class="dir" /><span class="n">{{ repo.nameOfBm(bmDel) }}</span><span class="p">{{ bmDel.url }}</span></div></div>
    </div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="close">{{ t('取消') }}</Btn>
      <Btn variant="red" @click="(repo.removeBookmark(bmDel.id), close())">{{ t('删除书签') }}</Btn>
    </template>
  </Dialog>

  <!-- 删除 -->
  <Dialog v-if="as('delete')" :open="true" :title="delPaths.length === 1 ? t('删除 {n}？', { n: nameOf(delPaths[0]) }) : t('删除这 {n} 项？', { n: delPaths.length })" :icon="Trash2" danger :width="484" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('在服务器上直接删除，会产生一次新的提交。内容还在历史里，随时可以恢复。') }}</p>
      <div class="it-list"><div v-for="x in delAll" :key="x.p" class="it"><component :is="x.e?.kind === 'dir' ? Folder : fileIcon(nameOf(x.p))" :class="x.e?.kind" /><span class="n">{{ nameOf(x.p) }}</span><span class="p">{{ parentOf(x.p) || "/" }}</span></div></div>
      <div class="fld top">
        <label for="del-msg">{{ t('提交说明') }}</label>
        <div><textarea id="del-msg" v-model="delMsg" class="tx ui" data-autofocus spellcheck="false" @keydown="kb($event, submitDelete)" /></div>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="red" :disabled="!delMsg.trim()" @click="submitDelete"><Trash2 class="ic sm" />{{ t('删除并提交') }}</Btn>
    </template>
  </Dialog>

  <!-- 移动 / 复制 -->
  <Dialog v-if="mv" :open="true" :title="mv.copy ? (mv.paths.length === 1 ? t('复制 {n}', { n: nameOf(mv.paths[0]) }) : t('复制 {n} 项', { n: mv.paths.length })) : (mv.paths.length === 1 ? t('移动 {n}', { n: nameOf(mv.paths[0]) }) : t('移动 {n} 项', { n: mv.paths.length }))" :icon="mv.copy ? CopyPlus : FolderInput" :width="484" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ mv.copy ? t("在服务器上复制，带着历史（svn copy）。会产生一次新的提交。") : t("在服务器上直接移动，历史跟着走（svn move）。会产生一次新的提交。") }}{{ repo.past ? t("来源是 r{rev} 的样子。", { rev: repo.rev ?? "" }) : "" }}</p>
      <div class="it-list"><div v-for="p in mv.paths" :key="p" class="it"><component :is="repo.entryAt(p)?.kind === 'dir' ? Folder : fileIcon(nameOf(p))" :class="repo.entryAt(p)?.kind" /><span class="n">{{ nameOf(p) }}</span><span class="p">{{ parentOf(p) || "/" }}</span></div></div>
      <div>
        <div class="raw-l" style="margin-bottom: 6px">{{ mv.copy ? t("复制到") : t("移动到") }}</div>
        <RepoDirPick v-model="mvDest" :blocked="mv.copy ? [] : mv.paths" :home="parentOf(mv.paths[0])" />
        <div v-if="mvClash" class="note warn" style="margin-top: 8px"><span>{{ mvClash }}</span></div>
      </div>
      <div class="fld top">
        <label for="mv-msg">{{ t('提交说明') }}</label>
        <div><textarea id="mv-msg" v-model="mvMsg" class="tx ui" spellcheck="false" @input="mvTouched = true" @keydown="kb($event, submitMove)" /></div>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :disabled="mvSame || !!mvClash || !mvMsg.trim()" @click="submitMove">{{ mv.copy ? t("复制并提交") : t("移动并提交") }}</Btn>
    </template>
  </Dialog>

  <!-- 复制 / 新建分支或标签 -->
  <Dialog v-if="cp" :open="true" :title="cpKind === 'branch' ? t('新建分支') : cpKind === 'tag' ? t('新建标签') : t('复制 {n}', { n: nameOf(cp.path) })" :icon="cpKind === 'copy' ? CopyPlus : GitBranchPlus" :width="484" @close="close">
    <div class="rb-dlg">
      <div v-if="layerOk" class="fld" style="align-items: center">
        <label>{{ t('类型') }}</label>
        <Seg :model-value="cpKind" :options="[{ value: 'branch', label: t('分支') }, { value: 'tag', label: t('标签') }, { value: 'copy', label: t('普通复制') }]" @update:model-value="applyKind($event as 'copy' | 'branch' | 'tag')" />
      </div>
      <div class="fld" style="align-items: center">
        <label>{{ t('来源') }}</label>
        <div class="inp ro"><Folder /><span class="ell">/{{ cp.path }}</span><span class="chip-at">@{{ cpRev ?? "HEAD" }}</span></div>
      </div>
      <div v-if="repo.past" class="note info" style="margin: 0 0 0 74px"><span>{{ cpKind === "tag" ? t("从过去的版本 r{rev} 复制，新标签里是那时候的内容。", { rev: repo.rev ?? "" }) : t("从过去的版本 r{rev} 复制，新分支里是那时候的内容。", { rev: repo.rev ?? "" }) }}</span></div>
      <div class="fld">
        <label for="cp-name">{{ t('名称') }}</label>
        <div>
          <div :class="['inp', 'path', { err: !!cpErr || !!cpCheck.text }]">
            <Btn variant="ghost" size="xs" :title="`/${cpDir}`" @click="cpPick = !cpPick">{{ shortDir(cpDir) }}</Btn>
            <input id="cp-name" v-model="cpName" data-autofocus type="text" spellcheck="false" :placeholder="cpKind === 'branch' ? t('例如 fee-rules-v2') : cpKind === 'tag' ? t('例如 release-2.4.0') : ''" :aria-label="t('新名称')" @input="cpErr = ''" @keydown.enter.prevent="submitCopy" />
          </div>
          <div v-if="cpErr || cpCheck.text" class="fh" style="color: var(--c-conf)">{{ cpErr || cpCheck.text }}</div>
          <div v-else-if="cpName.trim()" class="fh mono">{{ t('会创建 /{cpTo}', { cpTo }) }}</div>
        </div>
      </div>
      <div v-if="cpPick" style="margin-left: 74px"><RepoDirPick v-model="cpDir" /></div>
      <div class="fld top">
        <label for="cp-msg">{{ t('提交说明') }}</label>
        <div><textarea id="cp-msg" v-model="cpMsg" class="tx ui" spellcheck="false" @input="cpTouched = true" @keydown="kb($event, submitCopy)" /></div>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :disabled="!cpMsg.trim()" @click="submitCopy">{{ cpKind === "branch" ? t("创建分支") : cpKind === "tag" ? t("创建标签") : t("复制并提交") }}</Btn>
    </template>
  </Dialog>

  <!-- 导入 -->
  <Dialog v-if="im" :open="true" :title="t('导入文件夹')" :icon="FolderInput" :width="540" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('把本地文件夹直接放进服务器（svn import），不需要先建工作副本。导入后它不会变成工作副本，要改的话再检出。') }}</p>
      <div class="fld" style="align-items: center">
        <label>{{ t('文件夹') }}</label>
        <div class="inp ro"><Folder /><span class="ell">{{ im.local }}</span><Btn variant="ghost" size="xs" @click="imChange">{{ t('更换…') }}</Btn></div>
      </div>
      <div class="fld" style="align-items: center">
        <label>{{ t('放到') }}</label>
        <div class="inp ro"><span class="ell">/{{ im.dest }}</span></div>
      </div>
      <div class="fld">
        <label for="im-name">{{ t('名称') }}</label>
        <div>
          <input id="im-name" v-model="imName" :class="['inp', { err: !!imCheck.text }]" data-autofocus type="text" spellcheck="false" />
          <div v-if="imCheck.text" class="fh" style="color: var(--c-conf)">{{ imCheck.text }}</div>
        </div>
      </div>
      <div v-if="imPre.phase === 'loading' && !imPre.data" class="imp"><div class="imp-h"><span class="muted" style="margin: 0">{{ t('正在数文件…') }}</span></div></div>
      <div v-else-if="imPre.phase === 'error'" class="note red"><span>{{ imPre.err }}</span></div>
      <div v-else-if="imPre.data" class="imp">
        <div class="imp-h"><b>{{ t('{n} 个文件', { n: imPre.data.files.toLocaleString("en-US") }) }}</b><span>{{ t('{dirs} 个目录，{n}', { dirs: imPre.data.dirs, n: bytesText(imPre.data.bytes) }) }}</span></div>
        <div v-for="it in imPre.data.top.slice(0, 5)" :key="it.name" class="it"><component :is="it.kind === 'dir' ? Folder : fileIcon(it.name)" :class="it.kind" /><span class="n">{{ it.name }}</span><span class="ct">{{ it.kind === "dir" ? t("{files} 个文件", { files: it.files }) : bytesText(it.bytes) }}</span></div>
        <div v-if="imPre.data.top.length > 5" class="imp-more">{{ t('还有 {n} 项', { n: imPre.data.top.length - 5 }) }}</div>
        <button type="button" :class="['imp-ign', { open: imIgn }]" @click="imIgn = !imIgn">
          <ChevronRight />
          <span>{{ imPre.data.skipped_files ? t("按忽略规则跳过 {skipped_files} 个文件", { skipped_files: imPre.data.skipped_files }) : t("没有被忽略的文件") }}</span>
        </button>
        <div :class="['imp-ib', { open: imIgn }]">
          <div>
            <div v-for="s in imPre.data.skipped" :key="s.rule" class="rules"><span class="mono" style="display: inline">{{ s.rule }}</span>　{{ t('{n} 个，例如 {examples}', { n: s.count, examples: listText(s.examples.slice(0, 2)) }) }}</div>
            <div class="rules">{{ imPre.data.rules_source === "config" ? t("规则来自你的 svn 配置（global-ignores）。") : t("规则来自svn 默认设置。") }}<span class="mono">{{ imPre.data.rules.join(" ") }}</span></div>
            <button type="button" class="ckl" @click="imNoIgnore = !imNoIgnore"><span :class="['cb', { on: imNoIgnore }]" /> {{ t('也导入被忽略的文件') }}<span class="muted">--no-ignore</span></button>
          </div>
        </div>
      </div>
      <div class="fld top">
        <label for="im-msg">{{ t('提交说明') }}</label>
        <div><textarea id="im-msg" v-model="imMsg" class="tx ui" spellcheck="false" @input="imTouched = true" @keydown="kb($event, submitImport)" /></div>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :disabled="!imPre.data || !imCheck.ok || !imMsg.trim() || imPre.data.files === 0" @click="submitImport">{{ t('导入并提交') }}</Btn>
    </template>
  </Dialog>

  <!-- 导出 -->
  <Dialog v-if="ex" :open="true" :title="t('导出 {name}', { name: ex.name })" :icon="FileDown" :width="520" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ ex.file ? t("把这个文件从服务器取到本地，不会建工作副本。") : t("把这一层的全部内容取到本地，不带 .svn 目录，也不是工作副本。") }}</p>
      <div class="fld" style="align-items: center">
        <label>{{ t('来源') }}</label>
        <div class="inp ro"><Link2 /><span class="ell">{{ ex.url }}</span></div>
      </div>
      <div class="fld" style="align-items: center">
        <label>{{ t('版本') }}</label>
        <Seg :model-value="exRevMode" :options="[{ value: 'head', label: repo.head ? t('最新 r{head}', { head: repo.head }) : t('最新') }, { value: 'rev', label: t('指定版本') }]" @update:model-value="exRevMode = $event as 'head' | 'rev'" />
      </div>
      <div v-if="exRevMode === 'rev'" class="fld">
        <label for="ex-rev">{{ t('版本号') }}</label>
        <div><input id="ex-rev" v-model="exRev" :class="['inp', 'mono']" type="text" inputmode="numeric" :placeholder="t('例如 4700')" data-autofocus @input="exErr = ''" /></div>
      </div>
      <div class="fld" style="align-items: center">
        <label for="ex-dest">{{ t('导出到') }}</label>
        <div class="inp path"><input id="ex-dest" v-model="exDest" type="text" spellcheck="false" @input="exErr = ''" /><Btn variant="ghost" size="xs" @click="exPick">{{ t('选择…') }}</Btn></div>
      </div>
      <div v-if="!ex.file" class="opt-row" style="margin-left: 74px"><Checkbox v-model="exExt" :label="t('不导出外部定义（svn:externals）')" /></div>
      <div v-if="exErr" class="note red" style="margin: 0 0 0 74px"><span>{{ exErr }}</span></div>
      <div class="fh" style="margin: -4px 0 0 74px; font-size: 11.5px; color: var(--ink-3)">{{ t('位置要么不存在，要么是空文件夹。') }}</div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" @click="submitExport"><FileDown class="ic sm" />{{ t('导出') }}</Btn>
    </template>
  </Dialog>

  <!-- 加锁 -->
  <Dialog v-if="as('lock')" :open="true" :title="t('给 {n} 加锁', { n: nameOf(as('lock')!.path) })" :icon="Lock" :width="484" @close="close">
    <div class="rb-dlg">
      <p class="dlg-desc" style="margin: 0">{{ t('加锁后别人不能提交这个文件，直到你提交或解锁。锁记在服务器上（svn lock）。') }}</p>
      <div>
        <div class="raw-l" style="margin-bottom: 6px">{{ t('锁说明') }}<span style="font-weight: 400"> {{ t('可选，别人查锁时会看到') }}</span></div>
        <textarea v-model="lkComment" class="tx ui" data-autofocus :placeholder="t('例如：改发票抬头字段，下午提交')" :aria-label="t('锁说明')" @keydown="kb($event, () => repo.doLock(as('lock')!.path, lkComment.trim(), false))" />
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" @click="repo.doLock(as('lock')!.path, lkComment.trim(), false)"><Lock class="ic sm" />{{ t('加锁') }}</Btn>
    </template>
  </Dialog>

  <!-- 别人锁着 -->
  <Dialog v-if="brk" :open="true" :title="t('{owner} 锁着 {n}', { owner: brk.owner, n: nameOf(brk.path) })" :icon="LockOpen" danger :width="484" @close="close">
    <div class="rb-dlg">
      <div class="kv-box">
        <div class="kv"><span class="muted">{{ t('锁的主人') }}</span><span>{{ brk.owner }}</span></div>
        <div v-if="brk.comment" class="kv"><span class="muted">{{ t('锁说明') }}</span><span>{{ t('「{comment}」', { comment: brk.comment }) }}</span></div>
      </div>
      <div class="note warn"><span>{{ t('可以强制解除他的锁，或把锁抢到自己名下。他再提交这个文件时会失败，需要重新加锁。请先和他确认。服务器可能不允许（取决于仓库的钩子设置）。') }}</span></div>
    </div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="close">{{ t('取消') }}</Btn>
      <Btn variant="out" @click="repo.doUnlock(brk.path, true)">{{ t('强制解锁') }}</Btn>
      <Btn variant="red" @click="repo.doLock(brk.path, '', true)">{{ t('抢走这把锁') }}</Btn>
    </template>
  </Dialog>

  <!-- 服务器拒绝：和提交 / 合并被拒绝共用一张说明卡 -->
  <RejectCard
    v-if="as('reject') && rej"
    :open="true"
    :kind="rej.kind"
    :target="rej.target"
    :user="rej.user"
    :what="rej.what"
    :msg="rej.msg"
    :message="rej.message"
    :hook="rej.hook"
    :hook-name="rej.hookName"
    :fault="rej.fault"
    :url="repo.current?.url ?? ''"
    :admin-note="adminNote"
    :retryable="!!rej.retry"
    @close="close"
    @copy="copyAdmin"
    @retry="retry"
  />
</template>

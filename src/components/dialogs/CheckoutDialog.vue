<script setup lang="ts">
import { Download, FolderOpen } from "lucide-vue-next";
import { openDialog as pickFolder } from "../../api/bridge";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../../api/runWithAuth";
import { onSvnProgress, svnCancel, svnCheckout, toCommandError } from "../../api/svn";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { useToastStore } from "../../stores/toast";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";

const ui = useUiStore();
const ws = useWorkspaceStore();
const toast = useToastStore();
const router = useRouter();
const c = ui.checkout;

const URL_RE = /^(svn|svn\+ssh|https?|file):\/\/\S+$/i;
const baseDir = ref("");
const destTouched = ref(false);

const urlOk = computed(() => URL_RE.test(c.url.trim()));
const revOk = computed(() => c.revMode === "head" || /^[1-9]\d*$/.test(c.rev.trim()));
const canSubmit = computed(() => urlOk.value && c.dest.trim() !== "" && revOk.value);
const running = computed(() => c.phase !== "form");

/** order-gateway from .../order-gateway/trunk or .../order-gateway/branches/x */
function suggestedName(url: string): string {
  const segs = url.replace(/[/\\]+$/, "").split("/").filter(Boolean);
  if (segs.length && /^(trunk)$/i.test(segs[segs.length - 1])) segs.pop();
  else if (segs.length > 1 && /^(branches|tags)$/i.test(segs[segs.length - 2])) segs.splice(-2);
  return segs[segs.length - 1] ?? "";
}
function joinPath(dir: string, name: string) {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.replace(/[/\\]+$/, "") + sep + name;
}

watch(
  () => c.url,
  (u) => {
    if (!destTouched.value && baseDir.value && URL_RE.test(u.trim())) {
      const n = suggestedName(u.trim());
      if (n) c.dest = joinPath(baseDir.value, n);
    }
  },
);

async function choose() {
  const picked = await pickFolder({ directory: true, multiple: false, title: "选择检出目录" });
  if (typeof picked !== "string") return;
  baseDir.value = picked;
  destTouched.value = false;
  const n = URL_RE.test(c.url.trim()) ? suggestedName(c.url.trim()) : "";
  c.dest = n ? joinPath(picked, n) : picked;
}

let off: (() => void) | null = null;

async function submit() {
  if (!canSubmit.value || running.value) return;
  c.phase = "running";
  c.error = "";
  c.filesDone = 0;
  c.currentFile = "";
  off = await onSvnProgress((p) => {
    if (p.op !== "checkout") return;
    c.filesDone = p.files_done ?? c.filesDone + 1;
    const m = p.line.match(/^[A-Z ]{1,5}\s+(.+)$/);
    c.currentFile = m ? m[1] : p.line;
  });
  const url = c.url.trim();
  const dest = c.dest.trim();
  const rev = c.revMode === "rev" ? Number(c.rev.trim()) : null;
  try {
    await runWithAuth((cred) => svnCheckout(url, dest, rev, cred));
    c.open = false;
    await ws.load();
    ws.select(dest);
    toast.success("检出完成");
    await router.push("/workspace");
  } catch (e) {
    const err = toCommandError(e);
    if ((c.phase as string) === "cancelling" || err.kind === "cancelled") {
      c.open = false;
    } else {
      c.phase = "form";
      c.error =
        err.kind === "dest_not_empty"
          ? "本地目录必须不存在或为空，请换一个目录。"
          : err.kind === "auth_required"
            ? "已取消登录。"
            : err.kind === "cert_untrusted"
              ? "已拒绝服务器证书。"
              : err.message;
    }
  } finally {
    off?.();
    off = null;
  }
}

async function cancel() {
  if (c.phase === "cancelling") return;
  c.phase = "cancelling";
  try {
    await svnCancel("checkout");
  } catch {
    /* the checkout promise settles on its own */
  }
}

function close() {
  if (!running.value) c.open = false;
}
onBeforeUnmount(() => off?.());
</script>

<template>
  <Dialog :open="c.open" :title="running ? '正在检出仓库' : '检出仓库'" :closable="!running" :backdrop-close="!running" @close="close">
    <template v-if="!running">
      <div class="field">
        <label class="label" for="co-url">仓库地址</label>
        <input id="co-url" v-model="c.url" class="input mono" type="text" placeholder="svn://、https://、file:// ……" spellcheck="false" autocapitalize="off" data-autofocus @keydown.enter.prevent="submit" />
      </div>
      <div class="field">
        <label class="label" for="co-dest">本地目录</label>
        <div class="input-row">
          <input id="co-dest" v-model="c.dest" class="input mono" type="text" spellcheck="false" @input="destTouched = true" @keydown.enter.prevent="submit" />
          <Btn @click="choose"><FolderOpen class="ic sm" />选择</Btn>
        </div>
      </div>
      <div class="field">
        <div class="label">版本</div>
        <div class="radio-group">
          <button type="button" class="radio-opt" role="radio" :aria-checked="c.revMode === 'head'" @click="c.revMode = 'head'">
            <span :class="['radio', { on: c.revMode === 'head' }]" /><span>最新</span>
          </button>
          <button type="button" class="radio-opt" role="radio" :aria-checked="c.revMode === 'rev'" @click="c.revMode = 'rev'">
            <span :class="['radio', { on: c.revMode === 'rev' }]" /><span>指定版本号</span>
          </button>
          <input
            v-model="c.rev"
            class="input sm-w mono"
            type="text"
            inputmode="numeric"
            placeholder="例如 4821"
            :disabled="c.revMode !== 'rev'"
            @keydown.enter.prevent="submit"
          />
        </div>
      </div>
      <div v-if="c.error" class="field-err">{{ c.error }}</div>
    </template>
    <template v-else>
      <div class="muted mono trunc" style="font-size: 12px">{{ c.url }}</div>
      <div class="progress-wrap">
        <div class="progress-meta">
          <span class="progress-status"><Download class="ic sm tint-blue" />正在下载文件…</span>
          <span class="mono" style="font-weight: 600">已下载 {{ c.filesDone }} 个文件</span>
        </div>
        <div class="progress-track"><div class="progress-bar indet" /></div>
      </div>
      <div class="file-now">
        <div class="file-now-k">当前文件</div>
        <div class="file-now-v mono trunc">{{ c.currentFile }}</div>
      </div>
    </template>
    <template #footer>
      <template v-if="!running">
        <Btn @click="close">取消</Btn>
        <Btn variant="primary" :disabled="!canSubmit" @click="submit">检出</Btn>
      </template>
      <Btn v-else :disabled="c.phase === 'cancelling'" @click="cancel">{{ c.phase === "cancelling" ? "正在取消…" : "取消" }}</Btn>
    </template>
  </Dialog>
</template>

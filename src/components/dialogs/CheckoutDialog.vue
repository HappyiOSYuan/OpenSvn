<script setup lang="ts">
import { CircleAlert, Download, FolderDown, FolderOpen } from "lucide-vue-next";
import { openDialog as pickFolder } from "../../api/bridge";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../../api/runWithAuth";
import { onSvnProgress, svnCancel, svnCheckout, toCommandError } from "../../api/svn";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import { usePodStore } from "../../stores/pod";
import "../../styles/setup.css";
import { useToastStore } from "../../stores/toast";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";

const ui = useUiStore();
const ws = useWorkspaceStore();
const toast = useToastStore();
const router = useRouter();
const pod = usePodStore();
const c = ui.checkout;
/** 检出失败：换成「检出失败」对话框（关闭 / 重试），表单里的内容保留。 */
const failed = ref(false);

const URL_RE = /^(svn|svn\+ssh|https?|file):\/\/\S+$/i;
const baseDir = ref("");
const destTouched = ref(false);

const urlOk = computed(() => URL_RE.test(c.url.trim()));
const revOk = computed(() => c.revMode === "head" || /^[1-9]\d*$/.test(c.rev.trim()));
const canSubmit = computed(() => urlOk.value && c.dest.trim() !== "" && revOk.value);
const running = computed(() => c.phase !== "form");
/** 进行中的检出不再占着对话框：进度在状态舱和侧栏临时卡里。 */
const showForm = computed(() => c.open && !running.value && !failed.value);
const showFailed = computed(() => c.open && !running.value && failed.value);
const destName = computed(() => c.dest.replace(/[/\\]+$/, "").split(/[/\\]/).pop() ?? "");
const REV_OPTIONS = [
  { value: "head" as const, label: "最新" },
  { value: "rev" as const, label: "指定版本号" },
];
/** 状态舱标题：settle-center/trunk（从地址推出，推不出就只有目录名）。 */
const podName = computed(() => {
  const segs = c.url.replace(/[/\\]+$/, "").split("/").filter(Boolean);
  const last = segs[segs.length - 1] ?? "";
  const name = suggestedName(c.url) || destName.value;
  return last && last !== name && name ? `${name}/${last}` : name || "新的工作副本";
});
const FAIL_NET = /E170013|E731001|E670002|E670003|Unable to connect|No such host|timed out/i;
const failDesc = computed(() => (FAIL_NET.test(c.error) ? "没有连上服务器，本地目录里没有留下文件。" : "检出没有完成，下面是 svn 的输出。"));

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
  failed.value = false;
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
    c.phase = "form";
    toast.success("检出完成");
    await router.push("/workspace");
  } catch (e) {
    const err = toCommandError(e);
    if ((c.phase as string) === "cancelling" || err.kind === "cancelled") {
      c.open = false;
      c.phase = "form";
      pod.result({ id: "checkout-cancelled", wcPath: null, tone: "ok", title: "已取消检出", sub: "svn 已停止，已下载的部分文件可能还留在本地目录" });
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
      failed.value = !["dest_not_empty", "auth_required", "cert_untrusted"].includes(err.kind);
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
function retry() {
  failed.value = false;
  void submit();
}

// 进行中：状态舱显示「正在检出 name/trunk」+ 当前文件 + 取消（StatusPod 里的同 id 条目由这里补上当前文件和取消按钮）。
watch(
  () => [c.phase, c.filesDone, c.currentFile] as const,
  ([phase, done, file]) => {
    if (phase !== "running" && phase !== "cancelling") return;
    const cancelling = phase === "cancelling";
    pod.task({
      id: "checkout",
      wcPath: null,
      title: cancelling ? "正在取消检出" : `正在检出 ${podName.value}`,
      sub: cancelling ? "等 svn 结束当前文件" : file || `已下载 ${done} 个文件`,
      sideText: cancelling ? "正在取消…" : "正在检出…",
      buttons: cancelling ? [] : [{ label: "取消", kind: "secondary", run: () => void cancel() }],
    });
  },
  { flush: "post" },
);
// 对话框重新打开（再次检出）时清掉上一次的失败状态
watch(
  () => c.open,
  (o) => {
    if (o && c.phase === "form" && !c.error) failed.value = false;
  },
);
onBeforeUnmount(() => off?.());
</script>

<template>
  <Dialog :open="showForm" title="检出仓库" :width="520" :icon="FolderDown" @close="close">
    <p class="dlg-desc" style="margin-bottom: 4px">从服务器取一份工作副本到这台电脑。</p>
    <div class="dg-form">
      <div class="field">
        <label class="label" for="co-url">仓库地址</label>
        <input id="co-url" v-model="c.url" class="input mono" type="text" placeholder="svn://、https://、file:// ……" spellcheck="false" autocapitalize="off" data-autofocus @keydown.enter.prevent="submit" />
      </div>
      <div class="field">
        <label class="label" for="co-dest">本地目录</label>
        <div class="input-row">
          <input id="co-dest" v-model="c.dest" class="input mono" type="text" spellcheck="false" @input="destTouched = true" @keydown.enter.prevent="submit" />
          <Btn variant="out" size="sm" @click="choose"><FolderOpen class="ic sm" />选择</Btn>
        </div>
        <div v-if="destName" class="dg-hint">会在这里新建文件夹 <span class="mono">{{ destName }}</span></div>
      </div>
      <div class="field">
        <div class="label">版本</div>
        <div class="dg-rev">
          <Seg v-model="c.revMode" :options="REV_OPTIONS" />
          <input
            v-if="c.revMode === 'rev'"
            v-model="c.rev"
            class="input sm-w mono"
            style="width: 130px"
            type="text"
            inputmode="numeric"
            placeholder="例如 4821"
            @keydown.enter.prevent="submit"
          />
        </div>
      </div>
      <div v-if="c.error" class="field-err">{{ c.error }}</div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">取消</Btn>
      <Btn variant="primary" :disabled="!canSubmit" @click="submit"><Download class="ic sm inv" />检出</Btn>
    </template>
  </Dialog>

  <Dialog :open="showFailed" title="检出失败" :width="520" :icon="CircleAlert" danger @close="close">
    <p class="dlg-desc" style="margin-bottom: 8px">{{ failDesc }}</p>
    <pre class="dg-raw">{{ c.error }}</pre>
    <template #footer>
      <Btn variant="out" @click="close">关闭</Btn>
      <Btn variant="primary" @click="retry">重试</Btn>
    </template>
  </Dialog>
</template>

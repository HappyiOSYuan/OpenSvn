<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, Download, FolderDown, FolderOpen } from "lucide-vue-next";
import { appPath, openDialog as pickFolder } from "../../api/bridge";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../../api/runWithAuth";
import { onSvnProgress, svnCheckoutAt, toCommandError } from "../../api/svn";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import SshNote from "../access/SshNote.vue";
import { useAccessStore } from "../../stores/access";
import { isSshKind } from "../../utils/access";
import { usePodStore } from "../../stores/pod";
import { checkoutRepoName } from "../../utils/wc";
import "../../styles/setup.css";
import { useToastStore } from "../../stores/toast";
import { useUiStore } from "../../stores/ui";
import { useRepoStore } from "../../stores/repo";
import { useWorkspaceStore } from "../../stores/workspace";

const ui = useUiStore();
const ws = useWorkspaceStore();
const toast = useToastStore();
const router = useRouter();
const pod = usePodStore();
const repo = useRepoStore();
const access = useAccessStore();
const c = ui.checkout;
/** 检出失败是 svn+ssh 的问题：失败对话框里给「看原因」。 */
const sshErr = ref<import("../../api/types").CommandError | null>(null);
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
const REV_OPTIONS = computed(() => [
  { value: "head" as const, label: c.fromRepo && c.headRev ? t("最新 r{headRev}", { headRev: c.headRev }) : t("最新") },
  { value: "rev" as const, label: c.fromRepo ? t("指定版本") : t("指定版本号") },
]);
const DEPTHS = [
  { v: "infinity" as const, get l() { return t("全部"); }, get s() { return t("目录和里面所有的内容"); } },
  { v: "files" as const, get l() { return t("只有这一层的文件"); }, get s() { return t("不取子目录"); } },
  { v: "immediates" as const, get l() { return t("只有直接子目录"); }, get s() { return t("这一层的文件和子目录，子目录先是空的"); } },
  { v: "empty" as const, get l() { return t("空"); }, get s() { return t("只建一个空的工作副本，之后按需取回"); } },
];
const FAIL_NET = /E170013|E731001|E670002|E670003|Unable to connect|No such host|timed out/i;
const failDesc = computed(() => (FAIL_NET.test(c.error) ? t("没有连上服务器，本地目录里没有留下文件。") : t("检出没有完成，下面是 svn 的输出。")));

const suggestedName = checkoutRepoName;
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
  const picked = await pickFolder({ directory: true, multiple: false, title: t("选择检出目录") });
  if (typeof picked !== "string") return;
  baseDir.value = picked;
  destTouched.value = false;
  const n = URL_RE.test(c.url.trim()) ? suggestedName(c.url.trim()) : "";
  c.dest = n ? joinPath(picked, n) : picked;
}

// From the repository browser the folder goes to <home>/work/<name> unless a place was picked.
watch(
  () => c.open,
  async (o) => {
    if (!o || !c.fromRepo || c.dest) return;
    const home = await appPath("home");
    if (!home || c.dest) return;
    baseDir.value = joinPath(home, "work");
    c.dest = joinPath(baseDir.value, c.nameHint || suggestedName(c.url));
  },
);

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
    sshErr.value = null;
    await runWithAuth((cred) => svnCheckoutAt(url, dest, { revision: rev, depth: c.fromRepo ? c.depth : undefined, credentials: cred }), { action: t("检出 {n}", { n: checkoutRepoName(url) }) });
    c.open = false;
    await ws.load();
    ws.select(dest);
    void repo.loadBookmarks();
    c.phase = "form";
    toast.success(() => t("检出完成"));
    await router.push("/workspace");
  } catch (e) {
    const err = toCommandError(e);
    if ((c.phase as string) === "cancelling" || err.kind === "cancelled") {
      c.open = false;
      c.phase = "form";
      pod.result({ id: "checkout-cancelled", wcPath: null, tone: "ok", title: () => t("已取消检出"), sub: () => t("已下载的文件已删除") });
    } else {
      c.phase = "form";
      c.error =
        err.kind === "dest_not_empty"
          ? t("本地目录必须不存在或为空，请换一个目录。")
          : err.kind === "auth_required"
            ? t("已取消登录。")
            : err.kind === "cert_untrusted"
              ? t("已拒绝服务器证书。")
              : err.message;
      failed.value = !["dest_not_empty", "auth_required", "cert_untrusted", "client_cert_required", "client_cert_rejected"].includes(err.kind);
      if (isSshKind(err.kind)) sshErr.value = err;
      if (err.kind === "client_cert_required" || err.kind === "client_cert_rejected") c.error = t("没有选客户端证书。");
    }
  } finally {
    off?.();
    off = null;
  }
}

function close() {
  if (!running.value) c.open = false;
}
function retry() {
  failed.value = false;
  void submit();
}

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
  <Dialog :open="showForm" :title="c.fromRepo ? c.title : t('检出仓库')" :width="c.fromRepo ? 540 : 520" :icon="FolderDown" @close="close">
    <p class="dlg-desc" style="margin-bottom: 4px">{{ t('从服务器取一份工作副本到这台电脑。') }}</p>
    <div class="dg-form">
      <div class="field">
        <label class="label" for="co-url">{{ t('仓库地址') }}</label>
        <input id="co-url" v-model="c.url" :readonly="c.fixedUrl" :class="['input', 'mono', { ro: c.fixedUrl }]" type="text" :placeholder="t('svn://、https://、file:// ……')" spellcheck="false" autocapitalize="off" data-autofocus @keydown.enter.prevent="submit" />
      </div>
      <SshNote v-if="!c.fixedUrl" :url="c.url" />
      <div class="field">
        <label class="label" for="co-dest">{{ t('本地目录') }}</label>
        <div class="input-row">
          <input id="co-dest" v-model="c.dest" class="input mono" type="text" spellcheck="false" @input="destTouched = true" @keydown.enter.prevent="submit" />
          <Btn variant="out" size="sm" @click="choose"><FolderOpen class="ic sm" />{{ t('选择') }}</Btn>
        </div>
        <div v-if="destName" class="dg-hint">{{ t('会在这里新建文件夹') }} <span class="mono">{{ destName }}</span></div>
      </div>
      <div class="field">
        <div class="label">{{ t('版本') }}</div>
        <div class="dg-rev">
          <Seg v-model="c.revMode" :options="REV_OPTIONS" />
          <input
            v-if="c.revMode === 'rev'"
            v-model="c.rev"
            class="input sm-w mono"
            style="width: 130px"
            type="text"
            inputmode="numeric"
            :placeholder="t('例如 4821')"
            @keydown.enter.prevent="submit"
          />
        </div>
      </div>
      <div v-if="c.fromRepo" class="field">
        <div class="label">{{ t('深度') }}</div>
        <div class="dep" role="radiogroup" :aria-label="t('检出深度')">
          <div v-for="d in DEPTHS" :key="d.v" :class="['o', { on: c.depth === d.v }]" role="radio" :aria-checked="c.depth === d.v" tabindex="0" @click="c.depth = d.v" @keydown.enter.prevent="c.depth = d.v" @keydown.space.prevent="c.depth = d.v">
            <span class="rd" /><span class="l">{{ d.l }}</span><span class="f">{{ d.v === "infinity" ? "" : `--depth ${d.v}` }}</span><span class="s">{{ d.s }}</span>
          </div>
        </div>
        <div v-if="c.depth !== 'infinity'" class="dg-hint">{{ t('之后在工作区「全部文件」里右键目录，可以「取回」没取的目录，也可以把不需要的目录从工作副本中排除。') }}</div>
      </div>
      <div v-if="c.error" class="field-err">{{ c.error }}</div>
    </div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t('取消') }}</Btn>
      <Btn variant="primary" :disabled="!canSubmit" @click="submit"><Download class="ic sm inv" />{{ t('检出') }}</Btn>
    </template>
  </Dialog>

  <Dialog :open="showFailed" :title="t('检出失败')" :width="520" :icon="CircleAlert" danger @close="close">
    <p class="dlg-desc" style="margin-bottom: 8px">{{ failDesc }}</p>
    <pre class="dg-raw">{{ c.error }}</pre>
    <template #footer>
      <Btn v-if="sshErr" variant="out" @click="access.showSsh(sshErr, retry)">{{ t('看原因和办法') }}</Btn>
      <Btn variant="out" @click="close">{{ t('关闭') }}</Btn>
      <Btn variant="primary" @click="retry">{{ t('重试') }}</Btn>
    </template>
  </Dialog>
</template>

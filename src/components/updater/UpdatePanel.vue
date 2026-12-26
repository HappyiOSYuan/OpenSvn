<script setup lang="ts">
import { ArrowRight, CircleAlert, Download, ExternalLink, FolderLock, Info, LoaderCircle, RefreshCw, RotateCw, ShieldX, TriangleAlert, WifiOff, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import appIcon from "../../assets/app-icon.png";
import { useUpdaterStore } from "../../stores/updater";
import { usePodStore } from "../../stores/pod";
import { fmtMb, fmtReleaseDate } from "../../utils/updateFmt";
import Btn from "../ui/Btn.vue";
import { focusTopDialog, useDialogLayer } from "../ui/dialogStack";
import MdView from "./MdView.vue";
import { t } from "../../i18n";
import "../../styles/updater.css";

/**
 * 新版本弹窗：主动弹出（useUpdatePrompt）或点侧栏胶囊打开。「稍后」、关闭按钮、Esc、点遮罩一样。
 * 主动弹出时焦点落在弹窗上，不落在按钮上，正在按回车或空格也不会触发更新。
 */
const up = useUpdaterStore();
const pod = usePodStore();
const card = ref<HTMLElement | null>(null);

const phase = computed(() => up.row);
const open = computed(() => up.panelOpen && !!phase.value);
const rel = computed(() => up.release);
const ver = computed(() => up.version);
const isWin = computed(() => up.platform === "win");
const dateText = computed(() => fmtReleaseDate(rel.value?.date ?? ""));
const sizeText = computed(() => (rel.value?.size ? fmtMb(rel.value.size) : ""));
const dl = computed(() => (up.state.kind === "downloading" ? up.state : null));
const pct = computed(() => Math.round(dl.value?.percent ?? 0));
const err = computed(() => (up.state.kind === "error" ? up.state : null));
const manual = computed(() => err.value?.errorKind === "location");
const busy = computed(() => up.busyOp);
const autoQuit = computed(() => up.prefs.update_install_on_quit);

/** 标题整句翻译，版本号放在 {ver} 上。 */
const keep = { ver: "{ver}" };
const heading = computed(() => {
  if (phase.value === "dl") return t("正在下载 OpenSvn {ver}", keep);
  if (phase.value === "ready") return t("OpenSvn {ver} 已准备好更新", keep);
  if (phase.value === "fail") {
    if (!ver.value) return t("检查更新没有成功");
    return manual.value ? t("新版本 {ver} 需要手动更新", keep) : t("新版本 {ver} 下载未完成", keep);
  }
  return t("发现新版本 OpenSvn {ver}", keep);
});
const headParts = computed(() => heading.value.split("{ver}"));

/** 失败和手动更新的说明。 */
const alert = computed(() => {
  const e = err.value;
  if (!e) return null;
  if (e.errorKind === "location") {
    const at = { icon: FolderLock, path: e.path };
    if (e.reason === "dmg") return { ...at, t: t("OpenSvn 正在从磁盘映像里运行，无法自动替换"), p: t("磁盘映像是只读的，无法自动更新。把 OpenSvn 拖进「应用程序」文件夹后再打开，以后就能自动更新；这次可以先手动下载安装。") };
    if (e.reason === "admin") return { ...at, t: t("没有权限替换安装目录里的 OpenSvn"), p: t("当前安装目录需要管理员权限才能写入，OpenSvn 不会静默申请。请手动下载安装包后运行安装。") };
    return { ...at, t: t("OpenSvn 所在的文件夹不能写入，无法自动替换"), p: t("把 OpenSvn 移到「应用程序」文件夹后再打开，以后就能自动更新；这次可以先手动下载安装。") };
  }
  const path = undefined;
  if (e.errorKind === "network") {
    const tail = t("检查网络或代理后重试，也可以直接前往发布页手动下载安装包。");
    return { icon: WifiOff, path, t: t("连不上 GitHub，新版本没下载成功"), p: e.bytes ? t("下载到 {size} 时连接断开。{tail}", { size: fmtMb(e.bytes), tail }) : tail };
  }
  if (e.errorKind === "verify") return { icon: ShieldX, path, t: t("安装包校验不通过，已删除临时文件"), p: t("下载的文件与发布页登记的校验值不一致，可能未下载完整。请重试下载，或前往发布页手动获取。") };
  return { icon: CircleAlert, path, t: t("更新没有完成"), p: e.message };
});

function platformOf(name: string): string {
  if (/\.exe$/i.test(name)) return "Windows";
  return /arm64/i.test(name) ? t("Mac（Apple 芯片）") : /x64/i.test(name) ? t("Mac（Intel）") : "Mac";
}
/** 发布说明里已经有「安装包」一节就不再补一张表。 */
// i18n-ignore: looks for the section in the release notes, which are written in Chinese whatever the UI language
const notesHaveAssets = computed(() => /安装包/.test(rel.value?.notes ?? ""));

const later = () => up.closePanel();
function skip() {
  if (ver.value) void up.skip(ver.value);
  up.closePanel();
}
async function retry() {
  if (err.value?.phase === "check") await up.check();
  else await up.download();
}
function getInstaller() {
  void up.openRelease();
  pod.result({ id: "update-opened", wcPath: null, tone: "ok", ttl: 3000, title: () => t("已在浏览器里打开发布页") });
}

// ---- 弹窗层：焦点、Esc、Tab ----
const layer = useDialogLayer(() => card.value);
const z = layer.z;
const under = layer.under;
let lastFocus: HTMLElement | null = null;
let counted = false;

/** Tab 的顺序：稍后、主操作、跳过、关闭。 */
const tabOrder = () => [...(card.value?.querySelectorAll<HTMLElement>("[data-tab]") ?? [])].filter((b) => !(b as HTMLButtonElement).disabled).sort((a, b) => Number(a.dataset.tab) - Number(b.dataset.tab));
function onKey(e: KeyboardEvent) {
  if (!layer.isTop()) return;
  if (e.key === "Escape") {
    e.stopPropagation();
    later();
  } else if (e.key === "Tab") {
    const items = tabOrder();
    if (!items.length) return;
    e.preventDefault();
    const i = items.indexOf(document.activeElement as HTMLElement);
    const next = i < 0 ? (e.shiftKey ? items.length - 1 : 0) : (i + (e.shiftKey ? -1 : 1) + items.length) % items.length;
    items[next].focus();
  }
}
function release() {
  document.removeEventListener("keydown", onKey, true);
  if (counted) {
    counted = false;
    pod.popOverlay();
  }
}
watch(
  open,
  async (now) => {
    if (now) {
      lastFocus = document.activeElement as HTMLElement | null;
      layer.open();
      document.addEventListener("keydown", onKey, true);
      counted = true;
      pod.pushOverlay();
      await nextTick();
      if (!layer.isTop()) return;
      const pick = up.autoOpened ? null : card.value?.querySelector<HTMLElement>(phase.value === "ready" && !busy.value ? "[data-primary]" : "[data-later]");
      (pick ?? card.value)?.focus();
    } else {
      release();
      if (layer.close()) {
        const back = up.autoOpened ? lastFocus : (document.querySelector<HTMLElement>("[data-au-row]") ?? lastFocus);
        back?.focus?.();
        focusTopDialog();
      }
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  release();
  if (layer.close()) focusTopDialog();
});

// 没有可说的了（跳过、已是最新）就收起
watch(phase, (p) => {
  if (!p && up.panelOpen) up.closePanel();
});
</script>

<template>
  <Teleport to="body">
    <Transition name="dlg">
      <div v-if="open" class="dlg-root" :class="{ 'dlg-under': under }" :style="{ zIndex: z }">
        <div class="scrim" />
        <div class="dlg-wrap upd-wrap" @mousedown.self="later">
          <div ref="card" class="dlg upd-dlg" role="dialog" aria-modal="true" aria-labelledby="upd-title" tabindex="-1">
            <div class="upd-hd">
              <img :src="appIcon" alt="" class="app-icon-img" />
              <div class="upd-ht">
                <h2 id="upd-title">{{ headParts[0] }}<span v-if="ver" class="mono">{{ ver }}</span>{{ headParts[1] }}</h2>
                <div class="upd-meta">
                  <span v-if="ver" class="upd-ver"><span>{{ up.current }}</span><ArrowRight /><b>{{ ver }}</b></span>
                  <span v-else class="upd-ver">{{ up.current }}</span>
                  <span v-if="dateText">{{ dateText }}</span>
                  <span v-if="sizeText" class="mono">{{ sizeText }}</span>
                </div>
              </div>
              <Btn variant="ghost" size="sm" icon :title="t('稍后提醒（Esc）')" :aria-label="t('关闭')" data-tab="4" @click="later"><X /></Btn>
            </div>

            <div v-if="alert" :class="['upd-alert', { warn: manual }]">
              <div class="upd-at"><component :is="alert.icon" />{{ alert.t }}</div>
              <p>{{ alert.p }}</p>
              <span v-if="alert.path" class="upd-path">{{ alert.path }}</span>
            </div>

            <div class="upd-body">
              <MdView :source="rel?.notes ?? ''" />
              <template v-if="rel?.assets.length && !notesHaveAssets">
                <h4>{{ t("安装包") }}</h4>
                <table>
                  <thead><tr><th>{{ t("平台") }}</th><th>{{ t("文件") }}</th><th class="num">{{ t("大小") }}</th></tr></thead>
                  <tbody><tr v-for="a in rel.assets" :key="a.name"><td>{{ platformOf(a.name) }}</td><td class="mono">{{ a.name }}</td><td class="num">{{ a.size ? fmtMb(a.size) : "" }}</td></tr></tbody>
                </table>
              </template>
            </div>

            <div class="upd-ft">
              <p v-if="phase === 'avail'" class="upd-hint">{{ sizeText ? t("安装包 {size}，", { size: sizeText }) : "" }}{{ t("点击后先在后台下载，完成后再重启安装，不会丢失工作副本里的改动。") }}</p>
              <div v-else-if="phase === 'dl'">
                <div class="upd-pl"><b>{{ t("正在下载安装包") }}</b><span class="mono">{{ dl ? `${fmtMb(dl.bytes)} / ${fmtMb(dl.total)}` : "" }}　{{ pct }}%</span></div>
                <div class="upd-pb"><i :style="{ width: (dl?.percent ?? 0) + '%' }" /></div>
                <div class="upd-ps">{{ t("点「稍后」可先关掉窗口继续工作，下载好后侧栏底部会提示重启。") }}</div>
              </div>
              <template v-else-if="phase === 'ready'">
                <div v-if="busy" class="note warn"><TriangleAlert /><span>{{ busy.unsaved ? t("{what}，现在重启会丢掉它们。保存或放弃后，状态舱会再提醒你。", { what: busy.text }) : t("{what}，现在重启会把它打断。完成后，状态舱会再提醒你。", { what: busy.text }) }}</span></div>
                <div v-else-if="isWin" class="note"><Info /><span>{{ t("OpenSvn 会关闭并运行安装程序，装好后自动重新打开。若系统提示「Windows 已保护你的电脑」，点「更多信息」再点「仍要运行」。") }}</span></div>
                <div v-else class="note"><Info /><span>{{ t("新版本已下载完成{size}。OpenSvn 会关闭并替换为 {ver} 后自动重新打开{later}。", { size: sizeText ? t("（{detail}）", { detail: sizeText }) : "", ver, later: autoQuit ? t("；不着急的话，下次退出时也会自动装好") : "" }) }}</span></div>
              </template>

              <div class="upd-btns">
                <button v-if="ver" type="button" class="btn lk mute sm" data-tab="3" @click="skip">{{ t("跳过这个版本") }}</button>
                <span class="sp" />
                <button v-if="phase === 'fail' && !manual" type="button" class="btn out" data-tab="1" :title="t('在浏览器里打开 GitHub 发布页')" @click="getInstaller"><ExternalLink />{{ t("手动下载") }}</button>
                <button type="button" class="btn out" data-later data-tab="0" @click="later">{{ t("稍后") }}</button>
                <button v-if="phase === 'avail'" type="button" class="btn pri" data-primary data-tab="2" @click="up.download()"><Download />{{ t("更新并重启") }}</button>
                <button v-else-if="phase === 'dl'" type="button" class="btn pri" disabled><LoaderCircle class="spin" />{{ t("正在下载 {percent}%", { percent: pct }) }}</button>
                <button v-else-if="phase === 'ready'" type="button" :class="['btn', 'pri', { dis: !!busy }]" data-primary data-tab="2" :aria-disabled="!!busy" :title="busy ? (busy.unsaved ? t('钩子页有没保存的改动，保存或放弃后再重启') : t('正在进行 svn 操作，完成后再重启')) : undefined" @click="up.restart()"><RotateCw />{{ t("更新并重启") }}</button>
                <button v-else-if="manual" type="button" class="btn pri" data-primary data-tab="2" :title="t('在浏览器里打开 GitHub 发布页')" @click="getInstaller"><ExternalLink />{{ t("去发布页手动下载") }}</button>
                <button v-else type="button" class="btn pri" data-primary data-tab="2" @click="retry"><RefreshCw />{{ t("重试下载") }}</button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { CircleAlert, Download, ExternalLink, FolderLock, Info, RefreshCw, RotateCw, ShieldX, TriangleAlert, WifiOff, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import appIcon from "../../assets/app-icon.png";
import { useUpdaterStore } from "../../stores/updater";
import { usePodStore } from "../../stores/pod";
import { fmtMb, fmtReleaseDate } from "../../utils/updateFmt";
import MdView from "./MdView.vue";
import "../../styles/updater.css";

/**
 * 更新说明面板：从侧栏右侧弹出，非模态（点外面、Esc、关闭按钮都关）。
 * 面板底边始终在状态舱上方，不盖住它。
 */
const up = useUpdaterStore();
const pod = usePodStore();
const root = ref<HTMLElement | null>(null);

type Phase = "avail" | "dl" | "ready" | "fail";
const phase = computed<Phase | null>(() => {
  const r = up.row;
  return r;
});
const rel = computed(() => up.release);
const ver = computed(() => up.version);
const isWin = computed(() => up.platform === "win");
const dateText = computed(() => fmtReleaseDate(rel.value?.date ?? ""));
const sub = computed(() => `${dateText.value ? dateText.value + "，" : ""}当前是 ${up.current}`);

const dl = computed(() => (up.state.kind === "downloading" ? up.state : null));
const err = computed(() => (up.state.kind === "error" ? up.state : null));
const sizeText = computed(() => (rel.value?.size ? fmtMb(rel.value.size) : ""));

/** 失败说明（顶部红卡）。 */
const errView = computed(() => {
  const e = err.value;
  if (!e) return null;
  if (e.errorKind === "location") {
    if (e.reason === "dmg") return { icon: FolderLock, t: "OpenSvn 正在从磁盘映像里运行", p: "磁盘映像是只读的，没法替换。把 OpenSvn 拖进「应用程序」文件夹，从那里打开，以后就能自动更新。", path: e.path, retry: false };
    if (e.reason === "admin") return { icon: FolderLock, t: "没有权限替换安装目录里的 OpenSvn", p: "这个位置要管理员权限才能写入，OpenSvn 不会自己申请。下载安装包后手动运行，按提示安装即可。", path: e.path, retry: false };
    return { icon: FolderLock, t: "OpenSvn 所在的文件夹不能写入", p: "自动更新要把旧的 OpenSvn 换掉。把 OpenSvn 移到「应用程序」文件夹后再打开，以后就能自动更新；这次可以先手动下载安装。", path: e.path, retry: false };
  }
  const tail = "检查网络或代理后重试，也可以到发布页手动下载安装包。";
  if (e.errorKind === "network") return { icon: WifiOff, t: "连不上 GitHub，新版本没下载成功", p: e.bytes ? `下载到 ${fmtMb(e.bytes)} 时连接断开。${tail}` : tail, retry: true };
  if (e.errorKind === "verify") return { icon: ShieldX, t: "安装包校验不通过，已删除", p: "下载的文件和发布页登记的校验值对不上，可能没下完整或在途中被改动。重试会重新下载。", retry: true };
  return { icon: CircleAlert, t: "更新没有完成", p: e.message, retry: true };
});

const busy = computed(() => up.busyOp);
function platformOf(name: string): string {
  if (/\.exe$/i.test(name)) return "Windows";
  return /arm64/i.test(name) ? "Mac（Apple 芯片）" : /x64/i.test(name) ? "Mac（Intel）" : "Mac";
}
const autoQuit = computed(() => up.prefs.update_install_on_quit);
/** 发布说明里已经有「安装包」一节就不再补一张表。 */
const notesHaveAssets = computed(() => /安装包/.test(rel.value?.notes ?? ""));

function later() {
  up.closePanel();
}
function skip() {
  if (ver.value) void up.skip(ver.value);
  up.closePanel();
}
async function retry() {
  const e = err.value;
  if (e?.phase === "check") await up.check();
  else await up.download();
}
async function restart() {
  await up.restart();
}
function getInstaller() {
  void up.openRelease();
  pod.result({ id: "update-opened", wcPath: null, tone: "ok", ttl: 3000, title: "已在浏览器里打开发布页" });
}

// ---- 位置：不盖住状态舱 ----
const bottom = ref(16);
let poll = 0;
function place() {
  const el = document.querySelector<HTMLElement>(".pod");
  const me = root.value;
  if (!el || !me) {
    bottom.value = 16;
    return;
  }
  const r = el.getBoundingClientRect();
  const m = me.getBoundingClientRect();
  const overlapX = r.left < m.right + 8 && r.right > m.left - 8;
  bottom.value = overlapX && r.height > 0 ? Math.max(16, Math.round(window.innerHeight - r.top + 10)) : 16;
}
watch(
  () => up.panelOpen,
  async (open) => {
    window.clearInterval(poll);
    if (!open) return;
    await nextTick();
    place();
    poll = window.setInterval(place, 180);
    root.value?.querySelector<HTMLElement>(".au-ft .btn.pri:not(:disabled), .au-ft .btn.out")?.focus();
  },
  { immediate: true },
);
onBeforeUnmount(() => window.clearInterval(poll));

// ---- 关闭：Esc、点面板外 ----
function onDoc(e: MouseEvent) {
  const t = e.target as HTMLElement | null;
  if (!up.panelOpen || !t) return;
  if (root.value?.contains(t) || t.closest("[data-au-row], .pod, .au-keep")) return;
  up.closePanel();
}
function onKey(e: KeyboardEvent) {
  if (up.panelOpen && e.key === "Escape") {
    e.stopPropagation();
    up.closePanel();
    document.querySelector<HTMLElement>("[data-au-row]")?.focus();
  }
}
watch(
  () => up.panelOpen,
  (open) => {
    document.removeEventListener("mousedown", onDoc, true);
    document.removeEventListener("keydown", onKey, true);
    if (open) {
      document.addEventListener("mousedown", onDoc, true);
      document.addEventListener("keydown", onKey, true);
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDoc, true);
  document.removeEventListener("keydown", onKey, true);
});

// 没有可说的了（跳过、已是最新）就收起
watch(phase, (p) => {
  if (!p && up.panelOpen) up.closePanel();
});
</script>

<template>
  <Transition name="au-pan">
    <div v-if="up.panelOpen && phase" ref="root" class="au-pan glass3" role="dialog" :aria-label="`OpenSvn ${ver} 更新说明`" :style="{ bottom: bottom + 'px', maxHeight: `calc(100% - ${bottom + 16}px)` }">
      <div class="au-hd">
        <img :src="appIcon" alt="" class="app-icon-img" />
        <div class="au-ht">
          <h3>OpenSvn <span class="mono">{{ ver }}</span></h3>
          <p>{{ sub }}</p>
        </div>
        <button type="button" class="btn ic sm ghost" title="关闭" aria-label="关闭" @click="up.closePanel()"><X /></button>
      </div>

      <div v-if="errView" class="au-err">
        <div class="au-et"><component :is="errView.icon" />{{ errView.t }}</div>
        <p>{{ errView.p }}</p>
        <span v-if="errView.path" class="au-path">{{ errView.path }}</span>
      </div>

      <div class="au-md"><MdView :source="rel?.notes ?? ''" />
        <template v-if="rel?.assets.length && !notesHaveAssets">
          <h4>安装包</h4>
          <table>
            <thead><tr><th>平台</th><th>文件</th><th class="num">大小</th></tr></thead>
            <tbody><tr v-for="a in rel.assets" :key="a.name"><td>{{ platformOf(a.name) }}</td><td class="mono">{{ a.name }}</td><td class="num">{{ a.size ? fmtMb(a.size) : "" }}</td></tr></tbody>
          </table>
        </template>
      </div>

      <div class="au-ft">
        <Transition name="au-ft" mode="out-in">
          <div :key="phase + (busy ? 'b' : '')">
            <template v-if="phase === 'avail'">
              <p class="au-hint">{{ sizeText ? `安装包 ${sizeText}，` : "" }}在后台下载，不影响手上的工作。</p>
              <div class="au-btns">
                <button type="button" class="btn lk mute sm" @click="skip">跳过这个版本</button><span class="sp" />
                <button type="button" class="btn out" @click="later">稍后</button>
                <button type="button" class="btn pri" @click="up.download()"><Download />下载更新</button>
              </div>
            </template>
            <template v-else-if="phase === 'dl'">
              <div class="au-prog">
                <div class="au-pl"><b>正在下载</b><span class="mono">{{ dl ? `${fmtMb(dl.bytes)} / ${fmtMb(dl.total)}` : "" }}</span></div>
                <div class="au-pb"><i :style="{ width: (dl?.percent ?? 0) + '%' }" /></div>
                <div class="au-ps">可以继续工作，下载好后侧栏底部会提示重启</div>
              </div>
              <div class="au-btns">
                <button type="button" class="btn lk mute sm" @click="skip">跳过这个版本</button><span class="sp" />
                <button type="button" class="btn out" @click="later">稍后</button>
                <button type="button" class="btn pri" disabled><RotateCw />重启并更新</button>
              </div>
            </template>
            <template v-else-if="phase === 'ready'">
              <div v-if="busy" class="note warn"><TriangleAlert /><span>{{ busy.text }}，{{ busy.unsaved ? "现在重启会丢掉它们。保存或放弃后，状态舱会再提醒你。" : "现在重启会把它打断。完成后，状态舱会再提醒你。" }}</span></div>
              <div v-else-if="isWin" class="note"><Info /><span>OpenSvn 会关闭并运行安装程序，装好后自动重新打开。安装程序没有签名，Windows 可能提示「Windows 已保护你的电脑」：点「更多信息」，再点「仍要运行」。</span></div>
              <div v-else class="note"><Info /><span>OpenSvn 会关闭，换成新版本后自动重新打开。{{ autoQuit ? "不着急的话，下次退出时也会自动装好。" : "" }}</span></div>
              <div class="au-btns">
                <button type="button" class="btn lk mute sm" @click="skip">跳过这个版本</button><span class="sp" />
                <button type="button" class="btn out" @click="later">稍后</button>
                <button type="button" :class="['btn', 'pri', { dis: !!busy }]" :aria-disabled="!!busy" :title="busy ? (busy.unsaved ? '钩子页有没保存的改动，保存或放弃后再重启' : '正在进行 svn 操作，完成后再重启') : undefined" @click="restart"><RotateCw />重启并更新</button>
              </div>
            </template>
            <template v-else>
              <div class="au-btns">
                <button type="button" class="btn lk mute sm" @click="skip">跳过这个版本</button><span class="sp" />
                <button type="button" :class="['btn', errView?.retry ? 'out' : 'pri']" title="在浏览器里打开 GitHub 发布页" @click="getInstaller"><ExternalLink />下载安装包</button>
                <button v-if="errView?.retry" type="button" class="btn pri" @click="retry"><RefreshCw />重试</button>
              </div>
            </template>
          </div>
        </Transition>
      </div>
    </div>
  </Transition>
</template>

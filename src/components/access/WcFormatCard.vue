<script setup lang="ts">
import LogLink from "../ui/LogLink.vue";
import { ArrowRight, Check, ChevronDown, ChevronRight, CircleAlert, CircleArrowUp, Download, FolderUp, Info, LoaderCircle, RefreshCw, Settings, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { revealInFolder } from "../../api/bridge";
import { svnDetect } from "../../api/svn";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import { useSvnStore } from "../../stores/svn";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";
import { svnLabel, svnOfFormat } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import CopyCmd from "./CopyCmd.vue";

/**
 * 工作副本格式卡（handoff 2）：整块替换工作区、提交、历史、冲突四个页面。
 * 比本机 svn 旧：升级前先讲清楚谁还能打开、会动什么；升级中不给取消和撤销。比本机 svn 新：三条出路，没有「降级」。
 */
const props = defineProps<{ path: string; narrow?: boolean }>();
const access = useAccessStore();
const ws = useWorkspaceStore();
const svn = useSvnStore();
const ui = useUiStore();
const router = useRouter();

const issue = computed(() => access.issueOf(props.path));
const up = computed(() => access.upgradeOf(props.path));
const name = computed(() => ws.list.find((w) => w.path === props.path)?.name ?? "工作副本");
const win = computed(() => platformName.value === "windows");
const isNew = computed(() => issue.value?.kind === "new");
const failed = computed(() => up.value?.phase === "fail" ? up.value.error : null);
const running = computed(() => up.value?.phase === "running");
const done = computed(() => up.value?.phase === "done");

const fmt = computed(() => issue.value?.format ?? null);
const wcSvn = computed(() => fmt.value === 29 ? svnOfFormat(29) : "");
const expected = computed(() => issue.value?.expected ?? 31);
const toSvn = computed(() => svnOfFormat(expected.value) || "1.8 到 1.14");
const localSvn = computed(() => issue.value?.svnVersion ?? "");
const svnPath = computed(() => (svn.detection?.kind === "found" ? svn.detection.path : ""));

const showRaw = ref(false);
const redetecting = ref(false);

const title = computed(() => {
  if (failed.value) return failed.value.needs_old_svn_cleanup ? "没能升级：工作副本被锁住了" : "没能升级";
  return isNew.value ? "这个工作副本比本机的 svn 新" : "这个工作副本是旧版 svn 建的";
});
const lead = computed(() => {
  if (failed.value) return null;
  if (isNew.value) return `格式 ${fmt.value ?? "?"}，是更新版本的 svn 建的；本机 svn ${localSvn.value || ""} 只认到格式 ${expected.value}。工作副本本身没有问题。`;
  const from = fmt.value != null ? `格式 ${fmt.value}${wcSvn.value ? `（svn ${wcSvn.value} 建的）` : ""}` : "旧格式";
  return `${from}，本机 svn ${localSvn.value || ""} 要先升级到格式 ${expected.value}。`;
});

async function reveal() {
  try {
    await revealInFolder(props.path);
  } catch {
    /* nothing to reveal */
  }
}
function upgrade() {
  access.clearUpgradeFailure(props.path);
  void access.upgrade(props.path, name.value);
}
async function redetect() {
  redetecting.value = true;
  try {
    const d = await svnDetect();
    svn.apply(d);
    await access.checkFormat(props.path);
    const after = access.issueOf(props.path);
    if (after) access.setRedetected(props.path, `还是 svn ${d.kind === "found" || d.kind === "too_old" ? d.version : localSvn.value}，只认到格式 ${after.expected ?? expected.value}`);
  } catch {
    /* keep the card */
  } finally {
    redetecting.value = false;
  }
}
const stillText = computed(() => access.redetected[props.path] ?? "");
const brewCmd = computed(() => (/homebrew|Cellar|\/opt\/homebrew|\/usr\/local\/bin/i.test(svnPath.value) ? "brew upgrade subversion" : ""));
const cleanCmd = computed(() => failed.value?.old_svn_command || "svn cleanup");
const cdCmd = computed(() => (win.value ? `cd /d "${props.path}"` : `cd "${props.path}"`));
const rawText = computed(() => failed.value?.message || issue.value?.raw || "");
</script>

<template>
  <section class="paper ah-fmt">
    <div :class="['ah-fs', { 'ah-done': done }]">
      <div class="ah-fh">
        <div :class="['ic-box', failed ? 'red' : isNew ? '' : 'warn']"><CircleAlert v-if="failed" /><CircleArrowUp v-else-if="isNew" /><FolderUp v-else /></div>
        <div>
          <h3>{{ title }}</h3>
          <p v-if="failed && failed.needs_old_svn_cleanup"><b>工作副本没有被改动</b>，还是格式 {{ failed.wc_format ?? fmt }}。新版 svn 清不掉旧格式留下的锁，要先用原来的 svn 清理一次。</p>
          <p v-else-if="failed"><b>工作副本没有被改动</b>{{ fmt != null ? `，还是格式 ${fmt}` : "" }}。下面是 svn 的原始报错，可以拿去问人。</p>
          <p v-else>{{ lead }}</p>
        </div>
      </div>

      <!-- 升级失败 -->
      <template v-if="failed">
        <div v-if="failed.needs_old_svn_cleanup" class="ah-steps">
          <div class="ah-step">
            <span class="n">1</span>
            <div>
              <div class="t">用建这个工作副本的旧版 svn（或同版本的 TortoiseSVN）在这个文件夹里运行清理</div>
              <CopyCmd :text="cdCmd" />
              <CopyCmd :text="cleanCmd" />
              <div v-if="win" class="fh">没有命令行的话，在文件夹上右键，选 TortoiseSVN，再选「清理」。</div>
            </div>
          </div>
          <div class="ah-step"><span class="n">2</span><div><div class="t">回到这里，再升级一次</div></div></div>
        </div>
        <div v-if="failed.needs_old_svn_cleanup" class="note info"><Info class="ic" /><span>电脑上没有旧版 svn 的话，重新检出一份最省事。本地改动先手动复制出来。</span></div>
        <div class="ah-fb">
          <Btn variant="primary" @click="upgrade"><RefreshCw class="ic sm inv" />再升级一次</Btn>
          <Btn variant="out" @click="ui.openCheckout()"><Download class="ic sm" />重新检出一份</Btn>
        </div>
        <div class="ah-rawbox"><div class="raw-l">svn 原始报错<LogLink /></div><pre class="dg-raw selectable">{{ rawText }}</pre></div>
      </template>

      <!-- 比本机 svn 新 -->
      <template v-else-if="isNew">
        <div class="ah-strip gap">
          <div class="ah-fv from"><span class="k">本机 svn {{ localSvn }}</span><b>认到格式 {{ expected }}</b><span class="s mono" :title="svnPath">{{ svnPath }}</span></div>
          <div class="ah-arw"><ArrowRight /></div>
          <div class="ah-fv to"><span class="k">这个工作副本</span><b>格式 {{ fmt ?? "?" }}</b><span class="s">更新版本的 svn 建的</span></div>
        </div>
        <div class="ah-opts">
          <div class="ah-opt">
            <span class="oi"><CircleArrowUp /></span>
            <div class="ob">
              <div class="t">更新本机的 svn</div>
              <div v-if="win" class="s">下载最新的 TortoiseSVN，安装时勾选「command line client tools」。</div>
              <template v-else-if="brewCmd"><div class="s">本机的 svn 是 Homebrew 装的，在终端里运行：</div><CopyCmd :text="brewCmd" /></template>
              <div v-else class="s">用你当初安装 svn 的方式更新它（Homebrew、MacPorts 或官方安装包）。</div>
            </div>
          </div>
          <div class="ah-opt">
            <span class="oi"><Settings /></span>
            <div class="ob"><div class="t">换用电脑上另一个 svn</div><div class="s">已经装了更新的 svn 的话，在设置里指定它。</div></div>
            <Btn variant="out" size="sm" @click="router.push('/settings')">去设置</Btn>
          </div>
          <div class="ah-opt">
            <span class="oi"><Download /></span>
            <div class="ob"><div class="t">用本机 svn 另外检出一份</div><div class="s">服务器上的内容不受影响，本地改动先复制出来。</div></div>
            <Btn variant="out" size="sm" @click="ui.openCheckout()">检出</Btn>
          </div>
        </div>
        <div class="ah-fb">
          <Btn variant="primary" :loading="redetecting" @click="redetect"><RefreshCw v-if="!redetecting" class="ic sm inv" />重新检测</Btn>
          <span class="muted ah-fbt">svn 不能把工作副本降级，所以没有「降级」这个选项。</span>
        </div>
        <div v-if="stillText" class="note warn" role="status"><Info class="ic" /><span>{{ stillText }}</span></div>
        <div v-if="issue?.raw" class="ah-fb"><button type="button" class="link-btn ah-rawb" @click="showRaw = !showRaw"><component :is="showRaw ? ChevronDown : ChevronRight" class="ic sm" />svn 原始报错</button></div>
        <div v-if="showRaw && issue?.raw" class="ah-rawbox"><pre class="dg-raw selectable">{{ issue.raw }}</pre></div>
      </template>

      <!-- 比本机 svn 旧 -->
      <template v-else>
        <div class="ah-strip">
          <div class="ah-fv from"><span class="k">现在</span><b>格式 {{ fmt ?? "?" }}</b><span class="s">{{ wcSvn ? `svn ${wcSvn} 建的` : "旧版 svn 建的" }}</span></div>
          <div class="ah-arw"><ArrowRight /></div>
          <div class="ah-fv to"><span class="k">升级后</span><b>格式 {{ expected }}</b><span class="s">{{ svnLabel(toSvn) }}</span></div>
        </div>
        <div class="ah-compat">
          <div class="col ok"><div class="h"><Check />升级后还能打开</div><ul><li>OpenSvn</li><li>{{ svnLabel("1.8") }} 及更新</li><li>TortoiseSVN 1.8 及更新</li></ul></div>
          <div class="col no"><div class="h"><X />升级后打不开</div><ul><li>{{ wcSvn ? `svn ${wcSvn} 及更早` : "建这个工作副本的旧版 svn 及更早" }}</li><li>{{ wcSvn ? `TortoiseSVN ${wcSvn} 及更早` : "同一时期的 TortoiseSVN" }}</li><li>还在用这些版本的脚本和构建机</li></ul></div>
        </div>
        <ul class="ah-facts">
          <li><Info />只改 <span class="mono">.svn</span> 里的记录，文件和没提交的改动原样保留。</li>
          <li><Info />不连服务器，一般几秒钟。</li>
          <li><Info />不能退回，不放心先把整个文件夹复制一份。</li>
        </ul>
        <div v-if="!running && !done" class="ah-fb">
          <Btn variant="primary" @click="upgrade"><FolderUp class="ic sm inv" />升级工作副本</Btn>
          <Btn variant="out" @click="reveal">{{ win ? "在资源管理器中显示" : "在访达中显示" }}</Btn>
          <span class="sp" />
          <button v-if="issue?.raw" type="button" class="link-btn ah-rawb" @click="showRaw = !showRaw"><component :is="showRaw ? ChevronDown : ChevronRight" class="ic sm" />svn 原始报错</button>
        </div>
        <div v-else class="ah-run" role="status">
          <ProgressBar class="thin" :value="null" />
          <div class="l"><span class="pic"><LoaderCircle class="ic spin" /></span>正在升级<span class="mono ell">{{ up?.dir || path }}</span><span class="sp" /><span class="muted">已升级 {{ up?.count ?? 0 }} 个目录</span></div>
          <div class="fh">升级时不要关闭 OpenSvn，也不要用别的 svn 操作这个文件夹。</div>
        </div>
        <div v-if="showRaw && issue?.raw && !running" class="ah-rawbox"><pre class="dg-raw selectable">{{ issue.raw }}</pre></div>
      </template>
    </div>
  </section>
</template>

<script setup lang="ts">
import { Check, ChevronDown, LoaderCircle, RefreshCw } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { extToolTry, extToolValidate, toCommandError } from "../../api/svn";
import { useDpStore } from "../../stores/diffplus";
import { usePodStore } from "../../stores/pod";
import { useSettingsStore } from "../../stores/settings";
import Btn from "../ui/Btn.vue";
import "../../styles/diffplus.css";

/** 设置里的「外部比较工具」一节：比较文件、解决冲突各选一个工具，也可以填自定义命令。 */
const settings = useSettingsStore();
const dp = useDpStore();
const pod = usePodStore();
const cfg = computed(() => settings.extTools);

const open = ref<"" | "diff" | "merge">("");
const root = ref<HTMLElement | null>(null);
function onDown(e: MouseEvent) {
  if (open.value && !(e.target as HTMLElement).closest(".ext-dd")) open.value = "";
}
function onKey(e: KeyboardEvent) {
  if (open.value && e.key === "Escape") {
    e.stopPropagation();
    open.value = "";
  }
}
onMounted(() => {
  document.addEventListener("mousedown", onDown, true);
  document.addEventListener("keydown", onKey, true);
  void dp.detect();
  customDiff.value = cfg.value.custom_diff;
  customMerge.value = cfg.value.custom_merge;
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDown, true);
  document.removeEventListener("keydown", onKey, true);
});

const found = computed(() => dp.tools.filter((t) => t.found));
const missing = computed(() => dp.tools.filter((t) => !t.found));
const none = computed(() => dp.report && found.value.length === 0);

const diffLabel = computed(() => {
  const t = cfg.value.diff_tool;
  return t === "none" ? "不用外部工具" : t === "custom" ? "自定义命令" : (dp.toolById(t)?.name ?? t);
});
const mergeLabel = computed(() => {
  const t = cfg.value.merge_tool;
  if (t === "same") return cfg.value.diff_tool === "none" ? "不用外部工具" : `和比较用同一个（${diffLabel.value}）`;
  return t === "none" ? "不用外部工具" : t === "custom" ? "自定义命令" : (dp.toolById(t)?.name ?? t);
});
const sameOk = computed(() => {
  const t = cfg.value.diff_tool;
  return t === "custom" ? true : t !== "none" && !!dp.toolById(t)?.can_merge;
});
const isCustom = computed(() => cfg.value.diff_tool === "custom" || cfg.value.merge_tool === "custom");
const picked = computed(() => (cfg.value.diff_tool === "none" || cfg.value.diff_tool === "custom" ? null : dp.toolById(cfg.value.diff_tool)));
const mergePicked = computed(() => {
  const id = dp.mergeId;
  return id === "none" || id === "custom" ? null : dp.toolById(id);
});

function chooseDiff(id: string) {
  open.value = "";
  void settings.setExtTools({ diff_tool: id });
}
function chooseMerge(id: string) {
  open.value = "";
  void settings.setExtTools({ merge_tool: id });
}

// ---- custom commands ----
const customDiff = ref("");
const customMerge = ref("");
const errDiff = ref("");
const errMerge = ref("");
async function validate(kind: "diff" | "merge") {
  const cmd = (kind === "diff" ? customDiff : customMerge).value.trim();
  const err = kind === "diff" ? errDiff : errMerge;
  err.value = "";
  if (cmd) {
    try {
      await extToolValidate(cmd, kind);
    } catch (e) {
      err.value = toCommandError(e).message;
      return;
    }
  }
  await settings.setExtTools(kind === "diff" ? { custom_diff: cmd } : { custom_merge: cmd });
}
const tried = ref(false);
async function tryIt() {
  const cmd = customDiff.value.trim();
  if (!cmd || errDiff.value) return;
  tried.value = true;
  try {
    await extToolTry(cmd, "diff");
    pod.result({ wcPath: null, tone: "ok", title: "已用自定义命令打开一对示例文件", sub: "看到两个文件并排就说明命令能用", ttl: 4000 });
  } catch (e) {
    errDiff.value = toCommandError(e).message;
  } finally {
    tried.value = false;
  }
}

const summary = computed(() => (found.value.length ? `找到 ${found.value.length} 个：${found.value.map((t) => t.name).join("、")}` : "这台电脑上没有找到支持的工具。支持 Kaleidoscope、FileMerge、Visual Studio Code、BBEdit、Beyond Compare、P4Merge，装好后点「重新检测」。"));
</script>

<template>
  <section id="st-ext" ref="root" class="st-sec">
    <h2 class="st-h">外部比较工具<span class="set-hs">在别的软件里看差异、解决冲突</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div><div class="st-l">比较文件</div><div class="st-sub">差异右上角的「用外部工具打开」</div></div>
        <div class="ext-dd">
          <Btn variant="out" size="sm" :on="open === 'diff'" aria-haspopup="menu" :aria-expanded="open === 'diff'" @click="open = open === 'diff' ? '' : 'diff'">{{ diffLabel }}<ChevronDown class="ic sm" /></Btn>
          <Transition name="pop">
            <div v-if="open === 'diff'" class="menu-pop ext-menu" role="menu" aria-label="比较文件用哪个工具">
              <div class="m-h">这台电脑上找到的</div>
              <button v-if="none" type="button" class="side-menu-item" disabled><span class="m-t">一个都没有找到</span></button>
              <button v-for="t in found" :key="t.id" type="button" role="menuitemradio" :aria-checked="cfg.diff_tool === t.id" class="side-menu-item" @click="chooseDiff(t.id)">
                <span class="m-t">{{ t.name }}<span class="m-s">{{ t.note ? `${t.note}，` : "" }}{{ t.path }}</span></span><span class="menu-check"><Check v-if="cfg.diff_tool === t.id" class="ic" /></span>
              </button>
              <template v-if="missing.length">
                <div class="m-h">没有找到</div>
                <button v-for="t in missing" :key="t.id" type="button" class="side-menu-item" disabled><span class="m-t">{{ t.name }}<span class="m-s">没有安装，或者装在了别的位置</span></span></button>
              </template>
              <div class="m-sep" />
              <button type="button" role="menuitemradio" :aria-checked="cfg.diff_tool === 'custom'" class="side-menu-item" @click="chooseDiff('custom')"><span class="m-t">自定义命令…</span><span class="menu-check"><Check v-if="cfg.diff_tool === 'custom'" class="ic" /></span></button>
              <button type="button" role="menuitemradio" :aria-checked="cfg.diff_tool === 'none'" class="side-menu-item" @click="chooseDiff('none')"><span class="m-t">不用外部工具<span class="m-s">只用 OpenSvn 自己的差异</span></span><span class="menu-check"><Check v-if="cfg.diff_tool === 'none'" class="ic" /></span></button>
            </div>
          </Transition>
        </div>
      </div>
      <div class="st-row">
        <div><div class="st-l">解决冲突</div><div class="st-sub">冲突页的「用外部工具解决」，三方合并</div></div>
        <div class="ext-dd">
          <Btn variant="out" size="sm" :on="open === 'merge'" aria-haspopup="menu" :aria-expanded="open === 'merge'" @click="open = open === 'merge' ? '' : 'merge'">{{ mergeLabel }}<ChevronDown class="ic sm" /></Btn>
          <Transition name="pop">
            <div v-if="open === 'merge'" class="menu-pop ext-menu" role="menu" aria-label="解决冲突用哪个工具">
              <button type="button" role="menuitemradio" :aria-checked="cfg.merge_tool === 'same'" class="side-menu-item" :disabled="!sameOk && cfg.diff_tool !== 'none'" @click="chooseMerge('same')">
                <span class="m-t">和比较文件用同一个<span class="m-s">{{ cfg.diff_tool === "none" ? "还没有选比较工具" : !sameOk ? `${diffLabel} 不支持三方合并` : diffLabel }}</span></span><span class="menu-check"><Check v-if="cfg.merge_tool === 'same'" class="ic" /></span>
              </button>
              <div class="m-sep" />
              <div class="m-h">这台电脑上找到的</div>
              <button v-if="none" type="button" class="side-menu-item" disabled><span class="m-t">一个都没有找到</span></button>
              <button v-for="t in found" :key="t.id" type="button" role="menuitemradio" :aria-checked="cfg.merge_tool === t.id" class="side-menu-item" :disabled="!t.can_merge" @click="chooseMerge(t.id)">
                <span class="m-t">{{ t.name }}<span class="m-s">{{ t.can_merge ? t.path : "不支持三方合并" }}</span></span><span class="menu-check"><Check v-if="cfg.merge_tool === t.id" class="ic" /></span>
              </button>
              <div class="m-sep" />
              <button type="button" role="menuitemradio" :aria-checked="cfg.merge_tool === 'custom'" class="side-menu-item" @click="chooseMerge('custom')"><span class="m-t">自定义命令…</span><span class="menu-check"><Check v-if="cfg.merge_tool === 'custom'" class="ic" /></span></button>
              <button type="button" role="menuitemradio" :aria-checked="cfg.merge_tool === 'none'" class="side-menu-item" @click="chooseMerge('none')"><span class="m-t">不用外部工具<span class="m-s">只在 OpenSvn 里解决冲突</span></span><span class="menu-check"><Check v-if="cfg.merge_tool === 'none'" class="ic" /></span></button>
            </div>
          </Transition>
        </div>
      </div>

      <div v-if="picked || mergePicked" class="st-row ext-cmd">
        <div class="st-l">命令</div>
        <div class="ext-cmds mono selectable">
          <div v-if="picked"><span>比较</span>{{ picked.diff_command }}</div>
          <div v-if="mergePicked?.merge_command"><span>解决冲突</span>{{ mergePicked.merge_command }}</div>
        </div>
      </div>

      <div v-if="isCustom" class="ext-custom">
        <label v-if="cfg.diff_tool === 'custom'" class="ext-f">
          <span>比较命令</span>
          <input v-model="customDiff" :class="['mono', { bad: errDiff }]" spellcheck="false" placeholder='例如 meld "$LEFT" "$RIGHT"' @blur="validate('diff')" @keydown.enter="validate('diff')" />
          <span v-if="errDiff" class="ext-err" role="alert">{{ errDiff }}</span>
        </label>
        <label v-if="cfg.merge_tool === 'custom' || cfg.diff_tool === 'custom'" class="ext-f">
          <span>解决冲突命令　<i>可以不填</i></span>
          <input v-model="customMerge" :class="['mono', { bad: errMerge }]" spellcheck="false" placeholder='例如 mergetool "$BASE" "$MINE" "$THEIRS" -o "$MERGED"' @blur="validate('merge')" @keydown.enter="validate('merge')" />
          <span v-if="errMerge" class="ext-err" role="alert">{{ errMerge }}</span>
        </label>
        <div class="ext-vars">可以用：<span class="mono">$LEFT</span> <span class="mono">$RIGHT</span> <span class="mono">$LEFT_TITLE</span> <span class="mono">$RIGHT_TITLE</span>　解决冲突另有 <span class="mono">$BASE</span> <span class="mono">$MINE</span> <span class="mono">$THEIRS</span> <span class="mono">$MERGED</span></div>
        <div v-if="cfg.diff_tool === 'custom'" class="ext-try"><Btn size="sm" variant="out" :loading="tried" :disabled="!customDiff.trim() || !!errDiff" @click="tryIt">试一下</Btn></div>
      </div>

      <div class="st-row foot ext-foot">
        <span class="st-sub ext-sum">{{ dp.report ? summary : "正在检测…" }}</span>
        <Btn variant="out" size="sm" :disabled="dp.detecting" @click="dp.detect(true)"><LoaderCircle v-if="dp.detecting" class="ic sm spin" /><RefreshCw v-else class="ic sm" />{{ dp.detecting ? "正在检测…" : "重新检测" }}</Btn>
      </div>
    </div>
  </section>
</template>

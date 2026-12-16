<script setup lang="ts">
import { Check, CircleAlert, File as FileIcon, RefreshCw, RotateCcw, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useConflictStore } from "../../stores/conflict";
import { plat, segEllipsis, sizeText } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import ConflictConfirm from "./ConflictConfirm.vue";

const props = defineProps<{ path: string; file: string; name: string; dir: string }>();
const cf = useConflictStore();
const st = computed(() => cf.get(props.path, props.file)!);
const detail = computed(() => st.value.detail!);
const right = computed(() => detail.value.right_revision);
const left = computed(() => detail.value.left_revision);
const server = computed(() => cf.serverOf(props.path, props.file, right.value));
const saving = computed(() => st.value.save === "saving");
const failed = computed(() => st.value.save === "failed");
const R = computed(() => (right.value != null ? `r${right.value}` : "服务器版本"));
const mineSize = computed(() => sizeText(detail.value.mine_size));
const theirsSize = computed(() => sizeText(detail.value.theirs_size));
const dirShort = computed(() => segEllipsis(props.dir, 48));
const confirming = ref(false);

const foot = computed(() =>
  st.value.binChoice === "mine"
    ? `已选：整个文件用我的（服务器改动仍保留在 ${R.value} 历史中，点击后确认）`
    : st.value.binChoice === "theirs"
      ? plat("已选：整个文件用服务器的（你的版本会先移到回收站，点击后确认）")
      : "请二选一：整个文件用我的，或整个文件用服务器的",
);

const text = computed(() => {
  const mine = mineSize.value ? `本地文件（${mineSize.value}）` : "本地文件";
  const theirs = theirsSize.value ? `服务器 ${R.value}（${theirsSize.value}）` : `服务器 ${R.value}`;
  if (st.value.binChoice === "mine") {
    return {
      title: "用本地二进制文件覆盖服务器改动？",
      desc: `将保留${mine}并标记已解决，${theirs}对该文件的本次改动将被丢弃，仍保留在服务器历史 ${R.value} 中，之后可再取回。`,
      label: "确认用我的并标记已解决",
    };
  }
  return {
    title: "用服务器二进制文件覆盖本地文件？",
    desc: plat(`将以${theirs}覆盖${mine}并标记已解决，你的本地版本${mineSize.value ? `（${mineSize.value}）` : ""}会先复制一份移到回收站，可从中找回。`),
    label: "确认用服务器的并标记已解决",
  };
});

function pick(c: "mine" | "theirs") {
  if (!saving.value) st.value.binChoice = c;
}
function onCardKey(e: KeyboardEvent) {
  if (saving.value) return;
  if (["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight"].includes(e.key)) {
    e.preventDefault();
    pick(st.value.binChoice === "mine" ? "theirs" : "mine");
  } else if (e.key === "Enter") {
    e.preventDefault();
    submit();
  }
}
function submit() {
  if (st.value.binChoice && !saving.value) confirming.value = true;
}
async function run() {
  await cf.saveBinary(props.path, props.file);
  confirming.value = false;
}
function reopen() {
  void cf.load(props.path, props.file, true);
}
</script>

<template>
  <div class="cf-panel cf-bin" tabindex="-1">
    <div class="dhead">
      <StatusBadge kind="conflict" /><span class="dh-name trunc">{{ name }}</span><span class="dh-dir mono trunc" :title="file">{{ dirShort }}</span>
      <span class="grow" />
      <span class="tag neutral">二进制</span>
    </div>

    <div v-if="failed" class="inline-err" role="alert">
      <div class="inline-err-top">
        <div class="inline-err-l"><CircleAlert class="ic sm tint-red" /><span>标记已解决失败，文件仍处于冲突状态</span></div>
        <div class="hunk-acts">
          <button v-if="st.stale" type="button" class="btn danger-soft xs" @click="reopen"><RotateCcw class="ic xs tint-red" />重新打开</button>
          <button v-else type="button" class="btn danger-soft xs" @click="run"><RotateCcw class="ic xs tint-red" />重试</button>
          <button type="button" class="banner-close err-x" aria-label="关闭" @click="st.save = 'idle'"><X class="ic sm tint-red" /></button>
        </div>
      </div>
      <pre class="inline-err-raw selectable">{{ st.saveError }}</pre>
    </div>

    <div :class="['bin-inline', { 'dim-lock': saving }]">
      <div class="bin-info">
        <div class="bin-info-ic"><FileIcon class="ic" /></div>
        <div class="grow">
          <div class="bin-info-title">二进制文件没有冲突标记，无法逐块合并</div>
          <div class="bin-info-desc">请在下方二选一，决定以本地完整文件还是服务器 {{ R }} 的完整文件作为最终结果。</div>
        </div>
      </div>

      <div class="choice-list" role="radiogroup" aria-label="处理方式">
        <div :class="['choice-card', { on: st.binChoice === 'mine' }]" role="radio" :aria-checked="st.binChoice === 'mine'" :tabindex="st.binChoice !== 'theirs' ? 0 : -1" @click="pick('mine')" @keydown="onCardKey">
          <span class="radio" />
          <div class="grow">
            <div class="choice-title"><span>整个文件用我的</span><span v-if="mineSize" class="tag mine mono">{{ mineSize }}</span></div>
            <div class="choice-desc">保留本地工作副本里的二进制文件并标记已解决，服务器 {{ R }} 的改动仍保留在服务器历史中，之后可再取回。</div>
          </div>
        </div>
        <div :class="['choice-card', { on: st.binChoice === 'theirs' }]" role="radio" :aria-checked="st.binChoice === 'theirs'" :tabindex="st.binChoice === 'theirs' ? 0 : -1" @click="pick('theirs')" @keydown="onCardKey">
          <span class="radio" />
          <div class="grow">
            <div class="choice-title"><span>整个文件用服务器的</span><span v-if="theirsSize" class="tag theirs mono">{{ theirsSize }}</span></div>
            <div class="choice-desc">{{ plat(`以服务器 ${R} 的二进制文件覆盖本地并标记已解决，你的本地版本会先移到回收站，可从中找回。`) }}</div>
            <div v-if="server?.author" class="bin-meta-grid"><span>提交人：<b>{{ server.author }}</b></span></div>
          </div>
        </div>
      </div>

      <div class="bin-base-note">
        <span class="bin-base-k">参考信息</span>
        <span class="mono trunc" :title="file">{{ left != null ? `基础版本 r${left}，` : "" }}完整路径：{{ file }}</span>
      </div>
    </div>

    <ProgressBar v-if="saving" />
    <div class="r-foot">
      <div class="r-foot-l">
        <RefreshCw v-if="saving" class="ic sm tint-blue spin" />
        <FileIcon v-else class="ic sm tint-blue" />
        <span class="trunc">{{ saving ? "正在标记已解决，请稍候…" : foot }}</span>
      </div>
      <div class="r-foot-r">
        <Btn v-if="st.stale" variant="primary" class="sm" @click="reopen"><RotateCcw class="ic xs inv" />重新打开</Btn>
        <Btn v-else variant="primary" class="sm" :loading="saving" :disabled="!st.binChoice" dim @click="submit"><template v-if="saving">正在保存…</template><template v-else><Check class="ic xs inv" />确认并标记已解决</template></Btn>
      </div>
    </div>

    <ConflictConfirm
      :open="confirming"
      :title="text.title"
      :desc="text.desc"
      :confirm-label="text.label"
      :busy="saving"
      @confirm="run"
      @close="confirming = false"
    />
  </div>
</template>

<script setup lang="ts">
import { Check, File as FileIcon, GitCommitHorizontal, Info } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useConflictStore } from "../../stores/conflict";
import { plat, segEllipsis, sizeText } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import CfFail from "./CfFail.vue";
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
const dirShort = computed(() => (props.dir ? `\u200E${segEllipsis(props.dir, 48)}\u200E` : ""));
const confirming = ref(false);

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
async function run(skip = false) {
  await cf.saveBinary(props.path, props.file, skip);
  if (!st.value?.snapFail) confirming.value = false;
}
function reopen() {
  void cf.load(props.path, props.file, true);
}
</script>

<template>
  <div class="cf-fill cf-bin" tabindex="-1">
    <div class="cf-dh">
      <span class="badge C" aria-label="冲突">C</span>
      <div class="cf-dt">
        <div class="fn trunc">{{ name }}</div>
        <div class="fp trunc" :title="file">{{ dirShort }}</div>
      </div>
      <span class="tag conf">二进制</span>
    </div>

    <CfFail v-if="failed" title="标记已解决失败，文件仍处于冲突状态" :raw="st.saveError" :stale="st.stale" can-retry @retry="run" @reopen="reopen" @close="st.save = 'idle'" />

    <div :class="['cf-scroll', { locked: saving }]">
      <div class="note info" style="margin: 0"><Info class="ic" /><span>二进制文件没有冲突标记，无法逐块合并，只能整个文件选一边。</span></div>
      <div class="cf-card">
        <h3>选择处理方式</h3>
        <div role="radiogroup" aria-label="处理方式">
          <div :class="['cf-opt', { on: st.binChoice === 'mine' }]" role="radio" :aria-checked="st.binChoice === 'mine'" :tabindex="st.binChoice !== 'theirs' ? 0 : -1" @click="pick('mine')" @keydown="onCardKey">
            <span :class="['radio', { on: st.binChoice === 'mine' }]" />
            <div style="flex: 1; min-width: 0">
              <div class="ot"><b>整个文件用我的</b><span v-if="mineSize" class="tag neu mono">{{ mineSize }}</span></div>
              <div class="os">保留本地工作副本里的二进制文件并标记已解决，服务器 {{ R }} 的改动仍保留在服务器历史中，之后可再取回。</div>
            </div>
          </div>
          <div :class="['cf-opt', { on: st.binChoice === 'theirs' }]" role="radio" :aria-checked="st.binChoice === 'theirs'" :tabindex="st.binChoice === 'theirs' ? 0 : -1" @click="pick('theirs')" @keydown="onCardKey">
            <span :class="['radio', { on: st.binChoice === 'theirs' }]" />
            <div style="flex: 1; min-width: 0">
              <div class="ot"><b>整个文件用服务器的</b><span v-if="theirsSize" class="tag neu mono">{{ theirsSize }}</span><span class="tag conf">需确认</span></div>
              <div class="os">{{ plat(`以服务器 ${R}${server?.author ? `（${server.author}）` : ""} 的二进制文件覆盖本地并标记已解决，你的本地版本会先移到回收站，可从中找回。`) }}</div>
            </div>
          </div>
        </div>
        <div class="base-n">
          <GitCommitHorizontal class="ic" />
          <span>{{ left != null ? `基础版本 r${left}` : "基础版本" }}</span>
          <span class="mono muted" :title="file">{{ file }}</span>
        </div>
        <div class="cf-foot">
          <span class="muted">{{ st.binChoice ? "" : "先选一种处理方式" }}</span>
          <Btn variant="primary" :loading="saving" :disabled="!st.binChoice" @click="submit">
            <template v-if="saving">正在保存…</template>
            <template v-else><Check class="ic" />确认并标记已解决</template>
          </Btn>
        </div>
      </div>
    </div>

    <ConflictConfirm
      :open="confirming"
      :icon="FileIcon"
      :title="text.title"
      :desc="text.desc"
      :confirm-label="text.label"
      :busy="saving"
      :snap-note="st.binChoice === 'theirs' ? '覆盖前也会把你的版本存为快照，之后可以在工作区顶栏「时光机」里恢复。' : undefined"
      :snap-err="st?.snapFail"
      skip-label="不存快照，仍要覆盖"
      @confirm="run(false)"
      @skip="run(true)"
      @close="confirming = false"
    />
  </div>
</template>

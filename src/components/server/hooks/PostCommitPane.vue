<script setup lang="ts">
import { T } from "../../../i18n/T";
import { Check, CircleCheck, FileCode, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, ref } from "vue";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import Btn from "../../ui/Btn.vue";
import ErrLine from "../ErrLine.vue";
import PaneHead from "./PaneHead.vue";
import SampleBar from "./SampleBar.vue";
import Toggle from "./Toggle.vue";
import { listText, t } from "../../../i18n";

const h = useHooksStore();
const sv = useServerStore();
const st = computed(() => h.msg);
const f = computed(() => h.msgForm);
const slot = computed(() => h.slot("post-commit"));
const off = computed(() => slot.value.exists && !slot.value.enabled);
const VARS = computed<[string, string][]>(() => [
  ["{rev}", t("版本号")],
  ["{author}", t("提交人")],
  ["{repo}", t("仓库名")],
]);
const ta = ref<HTMLTextAreaElement | null>(null);
async function insert(token: string) {
  const el = ta.value;
  if (!el) return;
  const at = el.selectionStart;
  f.value.message = f.value.message.slice(0, at) + token + f.value.message.slice(el.selectionEnd);
  await nextTick();
  el.focus({ preventScroll: true });
  el.setSelectionRange(at + token.length, at + token.length);
}
const rev = computed(() => (sv.repos.find((r) => r.name === sv.curRepo)?.youngest ?? 127) + 1);
const sample = computed(() =>
  f.value.message
    .trim()
    .split("{rev}").join(String(rev.value))
    .split("{repo}").join(sv.curRepo ?? "")
    .split("{author}").join(sv.users?.users[0]?.name ?? "zhou.mh"),
);
const canSave = computed(() => !!st.value && (h.msgDirty || (f.value.enabled && !st.value.installed)) && (!f.value.enabled || !!f.value.message.trim()));
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead>
      <h3>post-commit</h3>
      <span :class="['tag sm', off || st?.disabled ? 'mod' : st?.installed ? 'ok' : 'neu']">{{ off || st?.disabled ? t("已停用") : st?.installed ? t("已开启提示") : t("默认关闭") }}</span>
      <template #acts>
        <Btn v-if="slot.exists" variant="out" size="sm" :title="t('打开 post-commit 脚本')" @click="h.select('post-commit', true)"><FileCode class="ic sm" /><span class="hide-min">{{ t("脚本") }}</span></Btn>
        <Btn variant="primary" size="sm" :disabled="!canSave" :loading="h.busy === 'msg'" @click="h.saveMsg()"><Check class="ic sm inv" />{{ t("保存") }}</Btn>
      </template>
    </PaneHead>
    <SampleBar />
    <div class="hk-body">
      <ErrLine v-if="h.msgError" :text="h.msgError" />
      <div v-if="st?.disabled" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("post-commit 已停用") }}</b>{{ t("现在提交人看不到这条信息。点左侧开关启用，或重新保存。") }}</span></div>
      <div v-if="st?.modified.length" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("脚本被手动改过") }}</b><T k="{files}。保存会覆盖它们，覆盖前会先备份。"><template #files><span class="mono">{{ listText(st.modified) }}</span></template></T></span></div>
      <div v-if="st?.permission_issues.length" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("运行 svnserve 的账号可能用不了这些文件") }}</b><T k="{files}。重新保存一次会改回 755 / 644。"><template #files><span class="mono">{{ listText(st.permission_issues) }}</span></template></T></span><Btn variant="out" size="sm" @click="h.saveMsg()">{{ t("重新保存") }}</Btn></div>
      <div v-if="st?.existing_sample" class="note info"><span>{{ t("服务器上的 post-commit 是原样的 SVN 示例。开启后只备份它，不再运行。") }}</span></div>
      <div v-else-if="st?.existing_post_commit" class="note info"><span><T k="服务器上已有 post-commit。开启后它改名为 {file} 原样保留，先执行它，再显示下面的文字。"><template #file><span class="mono">post-commit.local</span></template></T></span></div>

      <div class="hk-sw-row">
        <span><b>{{ t("提交成功后显示自定义信息") }}</b><span>{{ t("提交完成并生成版本号后，把下面的文字发给提交人（默认关闭）") }}</span></span>
        <Toggle :on="f.enabled" :disabled="!st" :label="t('提交成功后显示自定义信息')" @toggle="f.enabled = !f.enabled" />
      </div>
      <div class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("关于其他客户端警告的说明") }}</b>{{ t("SVN 只在 post-commit 钩子返回非零退出码时才会把输出传回客户端。启用后，OpenSvn 会识别标记并显示为正常的成功提示；但 TortoiseSVN 和 svn 命令行会显示一条「post-commit hook failed」警告，提交本身已经成功。") }}</span></div>

      <div class="hk-f">
        <span class="hk-row hk-between">{{ t("提示文字") }}<span class="hk-row hk-wrap"><span class="muted">{{ t("插入变量") }}</span><button v-for="v in VARS" :key="v[0]" type="button" class="hk-var" :disabled="!f.enabled" @click="insert(v[0])">{{ v[0] }} {{ v[1] }}</button></span></span>
        <textarea ref="ta" v-model="f.message" class="ta2 hk-msg" :disabled="!f.enabled" maxlength="500" :aria-label="t('提交成功提示文字')" />
      </div>

      <div class="hk-f">
        <span>{{ t("两种客户端显示效果对照（示例提交 r{rev}）", { rev }) }}</span>
        <div class="hk-dual">
          <div class="hk-client">
            <div class="hk-client-h ok"><CircleCheck />{{ t("OpenSvn 客户端") }}</div>
            <pre data-preview="opensvn">{{ t("已提交 r{rev}", { rev }) }}
{{ sample }}</pre>
          </div>
          <div class="hk-client">
            <div class="hk-client-h warn"><TriangleAlert />{{ t("TortoiseSVN 与 svn 命令行") }}</div>
            <pre data-preview="other">Committed revision {{ rev }}.
Warning: post-commit hook failed (exit code 86) with output:
{{ sample }}</pre>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { t } from "../../i18n";
import LogLink from "../ui/LogLink.vue";
import { Copy, Lock, Pencil, ShieldX } from "lucide-vue-next";
import { computed } from "vue";
import { useNarrow } from "../../composables/useNarrow";
import Btn from "../ui/Btn.vue";
import PrecommitModal from "../commit/PrecommitModal.vue";
import "../../styles/branch.css";

/**
 * 服务器拒绝的说明卡（540 宽）：目录权限（authz）或 pre-commit 钩子，输出原样显示。
 * 仓库浏览器的所有改动被拒绝时用它，版式和提交 / 合并被拒绝的对话框一致。
 */
const props = defineProps<{
  open: boolean;
  kind: "authz" | "hook";
  /** 提交到哪里（仓库里的路径）。 */
  target: string;
  user: string;
  /** 要做的事 / 提交说明。 */
  what: string;
  msg: string;
  message: string;
  hook: string;
  /** 给管理员的说明（只有 authz 时显示）。 */
  adminNote: string;
  retryable: boolean;
}>();
const emit = defineEmits<{ close: []; copy: []; retry: [] }>();
const narrow = useNarrow();
const authz = computed(() => props.kind === "authz");
const sub = computed(() => (!authz.value ? t("服务器上的 pre-commit 钩子不允许这次提交。下面是钩子的输出，原样显示。") : props.user ? t("你的账号 {user} 没有 {target} 的写权限，只能看。", { user: props.user, target: props.target }) : t("你的账号 没有 {target} 的写权限，只能看。", { target: props.target })));
</script>

<template>
  <PrecommitModal :open="open" :title="authz ? t('服务器拒绝了这次改动') : t('服务器的提交检查拒绝了这次改动')" :sub="sub" tone="err" :width="540" :narrow="narrow" :body-max="narrow ? 380 : 560" closable @close="emit('close')">
    <template #icon><Lock v-if="authz" class="ic" /><ShieldX v-else class="ic" /></template>
    <div class="pk-body-in" style="display: flex; flex-direction: column; gap: 10px; padding: 2px 8px 4px">
      <dl class="rej-kv" style="margin: 0">
        <div><dt>{{ t('拒绝方式') }}</dt><dd>{{ authz ? t("目录权限（authz）") : t("提交检查（pre-commit 钩子）") }}</dd></div>
        <div><dt>{{ t('要做的事') }}</dt><dd>{{ what }}</dd></div>
        <div><dt>{{ t('提交说明') }}</dt><dd>{{ msg }}</dd></div>
      </dl>
      <div class="rej-l rej-lk">{{ authz ? t("svn 原始报错") : t("钩子输出") }}<LogLink /></div>
      <pre class="rej-raw">{{ authz ? message : hook || message }}</pre>
      <div class="note ok" style="margin: 0"><span><b>{{ t('服务器上什么都没有改。') }}</b>{{ authz ? t("可以把下面这段发给管理员，请他开权限或者帮你操作。") : t("按钩子的要求改一下提交说明，再提交一次。") }}</span></div>
      <template v-if="authz">
        <div class="rej-l">{{ t('给管理员的说明') }}</div>
        <pre class="rej-raw adm">{{ adminNote }}</pre>
      </template>
    </div>
    <template #footer>
      <span />
      <span class="pk-acts">
        <Btn variant="out" @click="emit('close')">{{ t('关闭') }}</Btn>
        <Btn v-if="!authz && retryable" variant="primary" data-autofocus @click="emit('retry')"><Pencil class="ic" />{{ t('改说明再提交') }}</Btn>
        <Btn v-else-if="authz" variant="primary" data-autofocus @click="emit('copy')"><Copy class="ic" />{{ t('复制给管理员的说明') }}</Btn>
      </span>
    </template>
  </PrecommitModal>
</template>

<script setup lang="ts">
import { T } from "../../i18n/T";
import { Ticket } from "lucide-vue-next";
import { useAccessStore } from "../../stores/access";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { t } from "../../i18n";

/** 仓库设了 bugtraq:warnifnoissue，提交说明里没有问题单号：提交前确认一次，可以继续提交。 */
const access = useAccessStore();
</script>

<template>
  <Dialog :open="access.warn.open" :title="t('提交说明里没有问题单号')" :width="440" :icon="Ticket" @close="access.answerNoIssue(false)">
    <p class="dlg-desc"><T k="这个仓库希望每次提交都写上问题单号（仓库属性 {prop}）。现在的说明里没有找到。可以回去补上，也可以照这样提交。"><template #prop><span class="mono">bugtraq:warnifnoissue</span></template></T></p>
    <template #footer>
      <Btn variant="out" data-autofocus @click="access.answerNoIssue(false)">{{ t("回去补上") }}</Btn>
      <Btn variant="primary" @click="access.answerNoIssue(true)">{{ t("仍然提交") }}</Btn>
    </template>
  </Dialog>
</template>

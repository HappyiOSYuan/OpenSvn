<script setup lang="ts">
import RelocateDialog from "./RelocateDialog.vue";
import RestoreDialog from "./RestoreDialog.vue";
import RevertPanel from "./RevertPanel.vue";
import UpToDialog from "./UpToDialog.vue";

/** 提交之后的全局弹层：撤销提交面板、恢复文件、更新到指定版本、服务器地址变了。 */
</script>

<template>
  <RevertPanel />
  <RestoreDialog />
  <UpToDialog />
  <RelocateDialog />
</template>

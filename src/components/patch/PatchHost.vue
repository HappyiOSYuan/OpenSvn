<script setup lang="ts">
import ApplyPatchPanel from "./ApplyPatchPanel.vue";
import PatchDrop from "./PatchDrop.vue";
import SavePatchDialog from "./SavePatchDialog.vue";

/** 补丁的全局弹层：保存为补丁、应用补丁、拖入遮罩。 */
</script>

<template>
  <SavePatchDialog />
  <ApplyPatchPanel />
  <PatchDrop />
</template>

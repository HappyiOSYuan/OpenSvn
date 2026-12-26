<script setup lang="ts">
import { ExternalLink } from "lucide-vue-next";
import { issueTip, issueTipText } from "./issueTip";
</script>

<template>
  <Teleport to="body">
    <div v-if="issueTip.open" class="ah-itip" :style="{ left: `${issueTip.x}px`, top: `${issueTip.y}px`, '--ax': `${issueTip.ax}px` }" role="tooltip">
      <div><ExternalLink />{{ issueTipText }}</div>
      <div class="u mono">{{ issueTip.url }}</div>
    </div>
  </Teleport>
</template>

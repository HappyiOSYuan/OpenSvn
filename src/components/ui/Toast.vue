<script setup lang="ts">
import { CircleAlert, CircleCheck, Info } from "lucide-vue-next";
import { useToastStore } from "../../stores/toast";

const toast = useToastStore();
</script>

<template>
  <Teleport to="body">
    <div class="toast-host" aria-live="polite">
      <TransitionGroup name="toast">
        <div v-for="t in toast.items" :key="t.id" :class="['toast', t.kind]" role="status">
          <CircleAlert v-if="t.kind === 'error'" class="ic sm" />
          <Info v-else-if="t.kind === 'info'" class="ic sm" />
          <CircleCheck v-else class="ic sm" />
          <span>{{ t.text }}</span>
        </div>
      </TransitionGroup>
    </div>
  </Teleport>
</template>

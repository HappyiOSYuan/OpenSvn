<script setup lang="ts">
import Skeleton from "../ui/Skeleton.vue";

/** Loading placeholder with the same rows as DiffView: column heads (30), hunk header (26), 20px lines with the gutter. */
withDefaults(defineProps<{ mode?: "split" | "inline"; compact?: boolean; rows?: number }>(), { mode: "split", compact: false, rows: 14 });
const W = [68, 82, 54, 76, 42, 88, 61, 49, 72, 36, 58, 80, 64, 46];
</script>

<template>
  <div :class="['dv', 'skeleton', mode, { compact }]" aria-hidden="true">
    <div v-if="mode === 'split' && !compact" class="dv-heads"><div class="dcol-h"><Skeleton :w="64" :h="9" /></div><div class="dcol-h"><Skeleton :w="64" :h="9" /></div></div>
    <div v-if="!compact" class="hunk"><Skeleton :w="92" :h="9" /><Skeleton :w="180" :h="9" class="soft" /></div>
    <div v-for="i in rows" :key="i" :class="['dv-row', { split: mode === 'split' }]">
      <template v-if="mode === 'split'">
        <div v-for="c in 2" :key="c" class="dl"><span class="ln"><Skeleton :w="16" :h="8" class="soft" /></span><span class="sign" /><span class="code"><Skeleton :w="`${W[(i + c * 5) % W.length]}%`" :h="10" :class="(i + c) % 2 ? 'soft' : ''" /></span></div>
      </template>
      <div v-else class="dl"><span class="ln"><Skeleton :w="16" :h="8" class="soft" /></span><span class="ln"><Skeleton :w="16" :h="8" class="soft" /></span><span class="sign" /><span class="code"><Skeleton :w="`${W[i % W.length]}%`" :h="10" :class="i % 2 ? 'soft' : ''" /></span></div>
    </div>
  </div>
</template>

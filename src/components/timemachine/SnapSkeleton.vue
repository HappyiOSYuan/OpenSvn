<script setup lang="ts">
import Skeleton from "../ui/Skeleton.vue";

/** Loading rows of the snapshot / stash lists: a day heading, then rows of the same size as `.snap` (tile 30, three text lines). */
withDefaults(defineProps<{ rows?: number }>(), { rows: 3 });
</script>

<template>
  <div aria-hidden="true" aria-busy="true">
    <div class="tm-day"><span class="tm-sk-day"><Skeleton :w="44" :h="10" /></span></div>
    <div v-for="i in rows" :key="i" class="snap">
      <div class="snap-r">
        <Skeleton shape="sq" class="tm-sk-si" />
        <div class="tm-sb">
          <div class="tm-sk-l t1"><Skeleton :w="`${48 + ((i * 17) % 30)}%`" :h="12" /></div>
          <div class="tm-sk-l t2"><Skeleton class="soft" :w="`${66 - ((i * 11) % 24)}%`" :h="9" /></div>
          <div class="tm-sk-l t3"><Skeleton class="soft" :w="`${52 - ((i * 7) % 16)}%`" :h="9" /></div>
        </div>
      </div>
    </div>
  </div>
</template>

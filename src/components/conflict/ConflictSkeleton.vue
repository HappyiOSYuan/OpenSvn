<script setup lang="ts">
import Skeleton from "../ui/Skeleton.vue";

/** Loading placeholder of a conflict file: the header (52) and two block cards like the text conflict view. */
const BODY = [[62, 78, 44], [70, 52, 84, 60, 74, 46, 66]];
</script>

<template>
  <div class="cf-fill" aria-busy="true">
    <div class="cf-dh">
      <Skeleton shape="sq" />
      <div class="cf-dt"><div class="cf-sk-fn"><Skeleton :w="170" :h="13" /></div><div class="cf-sk-fp"><Skeleton class="soft" :w="210" :h="9" /></div></div>
      <Skeleton shape="pill" :w="89" :h="26" /><Skeleton shape="pill" :w="101" :h="26" />
    </div>
    <div class="cf-chunks">
      <div v-for="(rows, c) in BODY" :key="c" class="ck">
        <div class="ck-h cf-sk-ckh"><Skeleton :w="c ? 150 : 180" :h="12" /><Skeleton class="soft" :w="80" :h="10" /></div>
        <div class="cf-sk-ckb"><div v-for="(w, i) in rows" :key="i" class="cf-sk-ln"><Skeleton :w="`${w}%`" :h="10" :class="i % 2 ? 'soft' : ''" /></div></div>
      </div>
    </div>
  </div>
</template>

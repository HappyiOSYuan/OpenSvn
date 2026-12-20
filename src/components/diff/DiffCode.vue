<script setup lang="ts">
import type { Seg } from "./syntax";

/** The code of one diff line: syntax and word-level highlight, plus (optionally) visible spaces, tabs and the line end. */
defineProps<{ segs: Seg[]; invisible?: boolean; eol?: "↵" | "␍↵" | null }>();
const segCls = (g: Seg) => [g.k && `syn-${g.k}`, g.w && "w"];
const pieces = (t: string) => t.split(/([ \t])/).filter((x) => x !== "");
</script>

<template>
  <span v-for="(g, j) in segs" :key="j" :class="segCls(g)"><template v-if="invisible"><template v-for="(p, k) in pieces(g.t)" :key="k"><span v-if="p === ' '" class="iv-s"> </span><span v-else-if="p === '\t'" class="iv-t">&#9;</span><template v-else>{{ p }}</template></template></template><template v-else>{{ g.t }}</template></span><span v-if="invisible && eol" class="iv-e" aria-hidden="true">{{ eol }}</span>
</template>

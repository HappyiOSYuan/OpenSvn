<script setup lang="ts">
import { computed } from "vue";
import { parseMd, type Inline } from "../../utils/mdLite";

/** 更新说明的 Markdown：只渲染数据，不渲染原始 HTML。链接在浏览器里打开。 */
const props = defineProps<{ source: string }>();
const blocks = computed(() => parseMd(props.source));
const first = (i: number) => i === 0;
function isAnchor(p: Inline): p is Extract<Inline, { t: "a" }> {
  return p.t === "a";
}
</script>

<template>
  <template v-for="(b, bi) in blocks" :key="bi">
    <h4 v-if="b.t === 'h'" :class="{ first: first(bi) }"><template v-for="(p, pi) in b.inline" :key="pi"><code v-if="p.t === 'code'">{{ p.text }}</code><template v-else>{{ p.text }}</template></template></h4>
    <p v-else-if="b.t === 'p'">
      <template v-for="(p, pi) in b.inline" :key="pi">
        <code v-if="p.t === 'code'">{{ p.text }}</code>
        <b v-else-if="p.t === 'b'">{{ p.text }}</b>
        <i v-else-if="p.t === 'i'">{{ p.text }}</i>
        <a v-else-if="isAnchor(p)" :href="p.href" target="_blank" rel="noopener noreferrer">{{ p.text }}</a>
        <template v-else>{{ p.text }}</template>
      </template>
    </p>
    <component :is="b.t" v-else-if="b.t === 'ul' || b.t === 'ol'">
      <li v-for="(item, ii) in b.items" :key="ii">
        <template v-for="(p, pi) in item" :key="pi">
          <code v-if="p.t === 'code'">{{ p.text }}</code>
          <b v-else-if="p.t === 'b'">{{ p.text }}</b>
          <i v-else-if="p.t === 'i'">{{ p.text }}</i>
          <a v-else-if="isAnchor(p)" :href="p.href" target="_blank" rel="noopener noreferrer">{{ p.text }}</a>
          <template v-else>{{ p.text }}</template>
        </template>
      </li>
    </component>
    <pre v-else-if="b.t === 'pre'">{{ b.text }}</pre>
    <table v-else-if="b.t === 'table'">
      <thead>
        <tr><th v-for="(c, ci) in b.head" :key="ci" :class="b.cls[ci] === 'num' ? 'num' : ''"><template v-for="(p, pi) in c" :key="pi">{{ p.text }}</template></th></tr>
      </thead>
      <tbody>
        <tr v-for="(r, ri) in b.rows" :key="ri">
          <td v-for="(c, ci) in r" :key="ci" :class="b.cls[ci]">
            <template v-for="(p, pi) in c" :key="pi">
              <a v-if="isAnchor(p)" :href="p.href" target="_blank" rel="noopener noreferrer">{{ p.text }}</a>
              <template v-else>{{ p.text }}</template>
            </template>
          </td>
        </tr>
      </tbody>
    </table>
  </template>
</template>

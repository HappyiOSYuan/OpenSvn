<script setup lang="ts">
import { AppWindow, CircleCheck, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useDpStore } from "../../stores/diffplus";
import Btn from "../ui/Btn.vue";
import "../../styles/diffplus.css";

/** 交给外部工具以后，冲突页正文换成这张卡：等工具关闭，然后看冲突标记有没有处理完。 */
const props = defineProps<{ wcPath: string; file: string }>();
const emit = defineEmits<{ again: []; leave: [] }>();
const dp = useDpStore();
const m = computed(() => dp.merges[dp.mergeKey(props.wcPath, props.file)]);
const name = computed(() => props.file.split("/").pop() ?? props.file);
const lines = computed(() => {
  const l = m.value?.left;
  const r = m.value?.right;
  return [
    { k: "基础版本", v: `${name.value}${l != null ? `.r${l}` : ""}` },
    { k: "我的", v: `${name.value}.mine` },
    { k: "服务器的", v: `${name.value}${r != null ? `.r${r}` : ""}` },
    { k: "结果写回", v: name.value },
  ];
});
const where = computed(() => (m.value?.markers.length ? `第 ${m.value.markers.join("、")} 行` : ""));
</script>

<template>
  <div v-if="m" :class="['ext-wait', m.phase]" role="status">
    <div class="ew-ic"><AppWindow v-if="m.phase === 'waiting'" class="ic" /><CircleCheck v-else-if="m.phase === 'done'" class="ic" /><TriangleAlert v-else class="ic" /></div>
    <h3 class="ew-t">
      <template v-if="m.phase === 'waiting'">正在 {{ m.tool }} 里解决</template>
      <template v-else-if="m.phase === 'done'">{{ m.tool }} 已关闭，冲突标记都处理掉了</template>
      <template v-else>{{ m.tool }} 已关闭，文件里还有 {{ m.remaining }} 处冲突标记</template>
    </h3>
    <p class="ew-s">
      <template v-if="m.phase === 'waiting'">改好后在 {{ m.tool }} 里保存并关闭，回到这里标记已解决。打开前时光机存了一份，改坏了可以退回。</template>
      <template v-else-if="m.phase === 'done'">文件里已经没有 <span class="mono">&lt;&lt;&lt;&lt;&lt;&lt;&lt;</span> 了。看一眼结果，再标记已解决。</template>
      <template v-else>{{ where }}还有 <span class="mono">&lt;&lt;&lt;&lt;&lt;&lt;&lt;</span>。可以回 {{ m.tool }} 接着改，或者回到 OpenSvn 里逐处选。</template>
    </p>
    <span v-if="m.phase === 'waiting'" class="ew-pill"><i class="ew-dot" />等 {{ m.tool }} 关闭</span>
    <dl class="ew-files mono">
      <template v-for="l in lines" :key="l.k"><dt>{{ l.k }}</dt><dd class="trunc">&lrm;{{ l.v }}</dd></template>
    </dl>
    <div class="ew-acts">
      <Btn variant="out" @click="emit('leave')">回到 OpenSvn 里解决</Btn>
      <Btn v-if="m.phase !== 'left'" variant="out" @click="emit('again')">再打开一次</Btn>
      <Btn v-if="m.phase === 'left'" variant="red-soft" @click="dp.markMerged(wcPath, file)">仍然标记已解决</Btn>
      <Btn v-if="m.phase === 'left'" variant="primary" @click="emit('again')">回 {{ m.tool }} 接着改</Btn>
      <Btn v-else variant="primary" @click="dp.markMerged(wcPath, file)">标记已解决</Btn>
    </div>
  </div>
</template>

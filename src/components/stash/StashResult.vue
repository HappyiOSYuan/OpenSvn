<script setup lang="ts">
import { t } from "../../i18n";
import LogLink from "../ui/LogLink.vue";
import { ArrowLeft, CircleAlert, CircleCheck, TriangleAlert, X } from "lucide-vue-next";
import { computed } from "vue";
import { useStashStore } from "../../stores/stash";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import { fileNameOf } from "../timemachine/tmUtil";

/** 取回没有完成（handoff 2.6 失败）：贮藏还在，可以重试。 */
const st = useStashStore();
const tm = useTmStore();
const r = computed(() => st.result!);
const partial = computed(() => r.value.files.length > 0);
const retryLabel = computed(() => (partial.value ? t("重试 {n} 个文件", { n: r.value.retry.length }) : t("重试")));
</script>

<template>
  <div class="tm-step">
    <div class="tm-h step">
      <Btn variant="ghost" size="sm" icon :title="t('返回')" @click="st.back()"><ArrowLeft /></Btn>
      <div class="tm-ht"><h3 class="trunc">{{ t('取回「{name}」', { name: st.detail?.name ?? st.current?.name ?? "" }) }}</h3></div>
      <span class="tm-sp" />
      <Btn variant="ghost" size="sm" icon :title="t('关闭')" @click="tm.close()"><X /></Btn>
    </div>
    <div class="tm-scroll tm-pad">
      <div class="res">
        <div :class="['res-ic', partial ? 'warn' : 'red']"><TriangleAlert v-if="partial" /><CircleAlert v-else /></div>
        <div>
          <h4>{{ r.title }}</h4>
          <p>{{ r.desc }}</p>
        </div>
      </div>
      <div v-for="f in r.files" :key="f.path" class="rfl" :title="f.path">
        <span :class="f.ok ? 'ok-c' : 'err-c'"><CircleCheck v-if="f.ok" class="ic" /><CircleAlert v-else class="ic" /></span>
        <span class="trunc">{{ fileNameOf(f.path) }}</span>
        <span :class="['act', { bad: !f.ok }]">{{ f.text }}</span>
      </div>
      <div v-if="r.raw.length" class="tm-raw">
        <div class="tm-raw-l rej-lk">{{ r.rawLabel }}<LogLink /></div>
        <pre class="state-code selectable">{{ r.raw.join("\n") }}</pre>
      </div>
    </div>
    <div class="tm-f">
      <Btn variant="out" size="sm" @click="st.dismissResult()">{{ t('关闭') }}</Btn>
      <Btn variant="primary" size="sm" :disabled="st.busy !== ''" :loading="st.busy !== ''" @click="st.retryResult()">{{ retryLabel }}</Btn>
    </div>
  </div>
</template>

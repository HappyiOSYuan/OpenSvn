<script setup lang="ts">
import { Clock, Plus, Trash2 } from "lucide-vue-next";
import { computed } from "vue";
import type { HookPeriod } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { DAYS, clock, dayChar, dayName, isAllDay, isOvernight, periodProblem, periodsText, serverClock, tidyTime, weekCover } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import { t } from "../../../i18n";

/** The restricted time: several periods (overnight ones included) and the week they add up to. */
const periods = defineModel<HookPeriod[]>({ required: true });
const h = useHooksStore();
const now = computed(() => serverClock(h.forms?.server_time ?? ""));
const week = computed(() => weekCover(periods.value));
const add = () => periods.value.push({ days: [1, 2, 3, 4, 5], start: "18:00", end: "09:00" });
function flip(p: HookPeriod, d: number) {
  p.days = p.days.includes(d) ? p.days.filter((x) => x !== d) : [...p.days, d].sort((a, b) => a - b);
}
const set = (p: HookPeriod, key: "start" | "end", e: Event) => {
  const el = e.target as HTMLInputElement;
  p[key] = tidyTime(el.value);
  el.value = p[key];
};
const full = (d: [number, number][]) => d.length === 1 && d[0][0] === 0 && d[0][1] === 1440;
const tip = (d: [number, number][], i: number) =>
  full(d)
    ? t("{day}：全天受限", { day: dayName(i + 1) })
    : d.length
      ? t("{day}：{times} 受限", { day: dayName(i + 1), times: d.map(([s, e]) => t("{start} 至 {end}", { start: clock(s), end: clock(e) })).join(t("；")) })
      : t("{day}：全天不限制", { day: dayName(i + 1) });
</script>

<template>
  <div class="hk-sect hk-periods">
    <div class="hk-sec-h">
      <span class="hk-sec-t"><Clock class="ic sm" />{{ t("限制生效的时间段") }}</span>
      <span class="hk-tz"><Clock aria-hidden="true" />{{ t("服务器时间 {day} {time} {zone}", { day: dayName(now.day), time: now.time, zone: now.zone }) }}</span>
      <Btn variant="out" size="xs" @click="add"><Plus class="ic sm" />{{ t("添加时段") }}</Btn>
    </div>
    <p v-if="!periods.length" class="hk-muted">{{ t("没有设时间段：任何时间都受限。") }}</p>
    <div v-for="(p, i) in periods" :key="i" class="hk-tr">
      <span class="hk-wk" role="group" :aria-label="t('选择星期')">
        <button v-for="d in DAYS" :key="d" type="button" :class="{ on: p.days.includes(d) }" :aria-pressed="p.days.includes(d)" :aria-label="dayName(d)" @click="flip(p, d)">{{ dayChar(d) }}</button>
      </span>
      <span class="hk-tr-t">
        <span class="hk-muted">{{ t("从") }}</span>
        <input class="hk-time" type="text" maxlength="5" :value="p.start" :aria-label="t('开始时间')" @change="set(p, 'start', $event)" />
        <span class="hk-muted">{{ t("至") }}</span>
        <input class="hk-time" type="text" maxlength="5" :value="p.end" :aria-label="t('结束时间')" @change="set(p, 'end', $event)" />
      </span>
      <span v-if="periodProblem(p)" class="hk-field-err" role="alert">{{ periodProblem(p) }}</span>
      <span v-else-if="isOvernight(p)" class="hk-tag is-pri">{{ t("跨午夜至次日 {end}", { end: p.end }) }}</span>
      <span v-else-if="isAllDay(p)" class="hk-tag is-neu">{{ t("全天") }}</span>
      <Btn class="hk-tr-x" variant="ghost" size="xs" icon :aria-label="t('删除时段')" :title="t('删除时段')" @click="periods.splice(i, 1)"><Trash2 class="ic sm" /></Btn>
    </div>
    <div class="hk-week">
      <div class="hk-week-h">
        <span>{{ t("受限汇总：{text}", { text: periodsText(periods) }) }}</span>
        <span class="hk-legend"><span><i class="on" />{{ t("仅放行已选") }}</span><span><i />{{ t("不限制") }}</span></span>
      </div>
      <div class="hk-week-g" :aria-label="t('周一至周日受限时段分布')" role="list">
        <div v-for="(d, i) in week" :key="i" role="listitem" class="hk-day" :title="tip(d, i)" :aria-label="tip(d, i)" :data-day="i + 1">
          <div><b>{{ dayName(i + 1) }}</b><span>{{ full(d) ? t("全天") : d.length ? t("部分") : t("不限") }}</span></div>
          <div class="hk-track"><span v-for="[s, e] in d" :key="s" :style="{ left: (s / 14.4).toFixed(2) + '%', width: ((e - s) / 14.4).toFixed(2) + '%' }" /></div>
        </div>
      </div>
    </div>
  </div>
</template>

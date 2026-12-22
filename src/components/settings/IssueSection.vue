<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useAccessStore } from "../../stores/access";
import { useSettingsStore } from "../../stores/settings";
import { useWorkspaceStore } from "../../stores/workspace";
import Btn from "../ui/Btn.vue";
import IssueRuleDialog from "../access/IssueRuleDialog.vue";
import { t } from "../../i18n";

/** 设置里的「问题单链接」（handoff 6.3）：每个工作副本一行，规则来自仓库属性（只读）或这台电脑上手填。 */
const access = useAccessStore();
const ws = useWorkspaceStore();
const settings = useSettingsStore();
const editing = ref<string | null>(null);

onMounted(() => void Promise.all(ws.list.map((w) => access.loadRules(w.path))));
const hue = (path: string) => {
  const h = settings.hueOf(path);
  return { "--wh": String(h.h), "--wsc": String(h.sc) };
};
const rl = (path: string) => access.rules[path];
const manualText = (path: string) => {
  const m = rl(path)?.manual;
  if (!m) return "";
  const eg = m.format === "hash" ? "#123" : m.format === "bracket" ? "[123]" : m.format === "prefix" ? `${m.prefix || "ABC"}-123` : (m.regex ?? "");
  return t("{example} 打开 {url}", { example: eg ?? "", url: m.url });
};
</script>

<template>
  <section id="st-issue" class="st-sec">
    <h2 class="st-h">{{ t("问题单链接") }}<span class="set-hs">{{ t("提交说明里的问题单号变成可以点开的链接") }}</span></h2>
    <div class="st-card">
      <div v-if="!ws.list.length" class="st-row"><div class="st-sub">{{ t("还没有工作副本") }}</div></div>
      <div v-for="w in ws.list" :key="w.path" :class="['st-row', { 'ah-rule': rl(w.path)?.source === 'repo' }]">
        <template v-if="rl(w.path)?.source === 'repo' && rl(w.path)?.repo">
          <div class="ah-rulehead"><div class="st-l"><i class="ah-wdot" :style="hue(w.path)" />{{ w.name }}</div><span class="st-tag add">{{ t("仓库属性") }}</span></div>
          <div class="ah-rkv mono selectable">
            <span class="k">bugtraq:logregex</span><span>{{ rl(w.path)!.repo!.logregex.join("\n") }}</span>
            <span class="k">bugtraq:url</span><span>{{ rl(w.path)!.repo!.url }}</span>
          </div>
          <p class="st-sub ah-rnote">{{ t("设在 {where} 上。要改就在工作副本里改属性再提交。", { where: rl(w.path)!.repo!.set_on === "." ? t("工作副本根目录") : `/${rl(w.path)!.repo!.set_on}` }) }}</p>
        </template>
        <template v-else>
          <div>
            <div class="st-l"><i class="ah-wdot" :style="hue(w.path)" />{{ w.name }}</div>
            <div class="st-sub">{{ rl(w.path)?.source === "manual" ? manualText(w.path) : t("没有设置") }}</div>
          </div>
          <div class="ah-rb">
            <span v-if="rl(w.path)?.source === 'manual'" class="st-tag mod">{{ t("这台电脑上设置") }}</span>
            <Btn variant="out" size="sm" @click="editing = w.path">{{ rl(w.path)?.source === "manual" ? t("编辑") : t("设置", { ctx: "action" }) }}</Btn>
          </div>
        </template>
      </div>
    </div>
  </section>
  <IssueRuleDialog :path="editing" @close="editing = null" />
</template>

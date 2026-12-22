<script setup lang="ts">
import { CircleAlert, ExternalLink, KeyRound, RotateCcw, UserX, X } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import { useRouter } from "vue-router";
import type { RepoAccess, RepoUser } from "../../api/types";
import { usePeopleStore } from "../../stores/people";
import { useServerStore } from "../../stores/server";
import { ACCESS, cappedBy, confText, scopeText, sectionText, whoText } from "../../utils/peopleText";
import { avHue, avTxt } from "../../utils/avatar";
import Btn from "../ui/Btn.vue";
import NoteEdit from "./NoteEdit.vue";

/** The picked account: state, note, groups, disable / enable, and where the picked access comes from. */
const props = defineProps<{ user: RepoUser; repo: RepoAccess | null; path: string; drawer?: boolean }>();
const emit = defineEmits<{ close: [] }>();
const sv = useServerStore();
const people = usePeopleStore();
const router = useRouter();

const note = computed(() => people.notesOf(sv.nodeId).users[props.user.name] ?? "");
const saveNote = (text: string) => people.saveNote(sv.nodeId, "user", props.user.name, text);
const picked = computed(() => {
  const r = props.repo;
  if (!r) return null;
  const sub = r.paths.find((p) => p.path === props.path);
  return sub ?? { path: "/", access: r.access, source: r.source };
});
const capped = computed(() => (props.repo && picked.value ? cappedBy(props.repo, picked.value.access, picked.value.source) : ""));
const blocked = computed(() => (people.blocked?.user === props.user.name ? people.blocked.message : ""));
const blockEl = ref<HTMLElement | null>(null);
const body = ref<HTMLElement | null>(null);
// Only this column scrolls to the refusal, never the window.
watch(blocked, async (m) => {
  if (!m) return;
  await nextTick();
  const box = body.value;
  const el = blockEl.value;
  if (box && el) box.scrollTop += Math.max(0, el.getBoundingClientRect().bottom - box.getBoundingClientRect().bottom + 8);
});

function go(tab: "acl" | "info") {
  const repo = props.repo?.repo;
  if (!repo) return;
  if (tab === "acl") people.jump = { repo, user: props.user.name };
  sv.tab = tab;
  void router.push(`/server/${encodeURIComponent(sv.nodeId)}/repo/${encodeURIComponent(repo)}`);
}
</script>

<template>
  <div :class="['paper c-inspector', { drawer }]" aria-label="账号与规则溯源">
    <div class="ph">
      <h3>账号与规则溯源</h3>
      <span class="sp" />
      <Btn v-if="drawer" variant="ghost" size="xs" icon title="关闭溯源栏" aria-label="关闭溯源栏" @click="emit('close')"><X class="ic" /></Btn>
    </div>
    <div ref="body" class="insp-body">
      <div :class="['insp-who', { off: user.disabled }]">
        <span class="sv-av" :style="{ '--ah': avHue(user.name) }">{{ avTxt(user.name) }}</span>
        <div class="insp-t">
          <div class="insp-n"><b class="mono ell" :title="user.name">{{ user.name }}</b><span :class="['tag sm', user.disabled ? 'mod' : 'ok']">{{ user.disabled ? "已停用" : "正常" }}</span></div>
          <div class="insp-s">{{ user.disabled ? "无法登录，密码、组与权限规则已保留" : `可登录节点，加入 ${user.groups.length} 个组` }}</div>
        </div>
      </div>

      <div>
        <span class="f-label">用户备注</span>
        <NoteEdit stacked :text="note" :label="`账号 ${user.name} 的备注`" placeholder="添加备注（仅 OpenSvn 显示，最多 100 字）" :save="saveNote" />
      </div>

      <div>
        <span class="f-label">所属组（{{ user.groups.length }}）</span>
        <div class="pu-g"><span v-for="g in user.groups" :key="g" class="gchip">@{{ g }}</span></div>
      </div>

      <div class="insp-acts">
        <Btn variant="out" size="sm" @click="sv.dlg = { kind: 'userReset', user: user.name }"><KeyRound class="ic sm" />重置密码</Btn>
        <Btn v-if="user.disabled" variant="primary" size="sm" @click="sv.dlg = { kind: 'userEnable', user: user.name }"><RotateCcw class="ic sm inv" />恢复账号</Btn>
        <Btn v-else variant="red-soft" size="sm" @click="sv.dlg = { kind: 'userDisable', user: user.name }"><UserX class="ic sm" />停用账号</Btn>
      </div>

      <div v-if="blocked" ref="blockEl" class="note red" role="alert">
        <CircleAlert class="ic" />
        <span class="note-body"><b>不能停用此账号</b><span>{{ blocked }}</span></span>
        <Btn variant="ghost" size="xs" icon title="关闭提示" aria-label="关闭提示" @click="people.blocked = null"><X class="ic" /></Btn>
      </div>

      <div class="insp-src">
        <span class="f-label">{{ repo?.judged_by === "server_conf" ? "仓库实际访问设置" : "命中规则来源" }}</span>
        <template v-if="repo && repo.judged_by === 'server_conf'">
          <p>仓库 <b class="mono">{{ repo.repo }}</b> 未使用节点的共享权限文件，无法按 authz 规则判断，当前按仓库自身设置生效：</p>
          <div><span class="perm-badge ext-val">{{ confText(repo) }}</span></div>
          <div class="c-authz-box">{{ `[general]\nanon-access = ${repo.anon_access}\nauth-access = ${repo.auth_access}${repo.authz_db ? `\nauthz-db = ${repo.authz_db}` : ""}` }}</div>
          <div class="insp-meta">
            配置文件：<span class="mono">{{ repo.repo }}/conf/svnserve.conf</span><br />
            <template v-if="user.disabled">账号 <span class="mono">{{ user.name }}</span> 已停用{{ repo.uses_passwd && !repo.sasl ? "，无法通过 conf/passwd 登录" : "" }}。</template>
            <template v-else-if="repo.uses_passwd">账号 <span class="mono">{{ user.name }}</span> 登录后将直接按上述设置访问。</template>
            <template v-else>这个仓库使用另一个账号文件，<span class="mono">{{ user.name }}</span> 不一定能登录。</template>
          </div>
          <Btn variant="out" size="sm" class="insp-go" @click="go('info')"><ExternalLink class="ic sm" /><span class="ell">查看 {{ repo.repo }} 访问设置</span></Btn>
        </template>
        <template v-else-if="repo && picked">
          <p>仓库 <b class="mono">{{ repo.repo }}</b> 的路径 <b class="mono">{{ picked.path }}</b> 生效为 <span :class="['perm-badge', ACCESS[picked.access].cls]">{{ ACCESS[picked.access].label }}</span></p>
          <template v-if="picked.source">
            <div class="c-authz-box">{{ [sectionText(repo.repo, picked.source), ...picked.source.rules.map((r) => `${r.principal} = ${r.access}`)].join("\n") }}</div>
            <div class="insp-meta">
              来源主体：<span class="mono">{{ picked.source.rules.map((r) => whoText(r.principal)).join("、") }}</span><br />
              规则路径：<span class="mono">{{ picked.source.section_path }}</span><br />
              生效范围：{{ scopeText(picked.source) === "所有仓库" ? "所有仓库共用（[/路径]）" : `仅 ${repo.repo} 仓库生效` }}
            </div>
          </template>
          <div v-else class="insp-meta">权限文件里没有匹配这个账号的规则，按无权限处理。</div>
          <div v-if="capped" class="insp-meta">{{ capped }}</div>
          <div v-if="repo.sasl" class="insp-meta">这个仓库使用 SASL 登录，不读 conf/passwd。</div>
          <div v-if="!repo.uses_passwd" class="insp-meta">这个仓库使用另一个账号文件，这个账号不一定能登录。</div>
          <Btn variant="out" size="sm" class="insp-go" @click="go('acl')"><ExternalLink class="ic sm" /><span class="ell">跳到 {{ repo.repo }} 权限表</span></Btn>
        </template>
        <div v-else class="insp-meta">在中间列表选择一个仓库或子目录，查看命中的 authz 原文与来源。</div>
      </div>
    </div>
  </div>
</template>

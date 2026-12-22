<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, Lock, LockKeyhole, LockOpen, LoaderCircle, RefreshCw } from "lucide-vue-next";
import { computed } from "vue";
import type { DirItem, ItemDetail } from "../../api/types";
import { useFilesStore } from "../../stores/files";
import { fmtWhen, isUnversioned } from "../../utils/files";
import Btn from "../ui/Btn.vue";
import type { FileActions } from "./useFileActions";

/** The right column of the inspector's detail tab: the lock of a file and the read-only list of svn properties. */
const props = defineProps<{ wc: string; item: DirItem; detail: ItemDetail | null; actions: FileActions }>();
const emit = defineEmits<{ tab: [t: "props"] }>();

const files = useFilesStore();
const entry = computed(() => files.of(props.wc).locks[props.item.path] ?? null);

const lockable = computed(() => {
  const i = props.item;
  return i.kind === "file" && !isUnversioned(i) && !["added", "deleted", "missing", "external"].includes(i.status) && !i.external;
});
const needsLock = computed(() => props.item.needs_lock);
const info = computed(() => entry.value?.info ?? null);
const mineLock = computed(() => info.value?.local ?? props.item.lock);
const propsEditable = computed(() => !isUnversioned(props.item) && !["missing", "deleted", "external"].includes(props.item.status));
const propList = computed(() => props.detail?.props ?? []);
const changed = computed(() => props.item.prop_status === "modified");
</script>

<template>
  <div v-if="lockable" class="sec">
    <div class="sec-h">{{ t("锁") }}</div>
    <!-- 锁被抢走 / 被打破 -->
    <div v-if="info && info.state === 'stolen'" class="lockcard lost">
      <LockKeyhole class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ t("你的锁被 {owner} 抢走了", { owner: info.server?.owner ?? t('别人') }) }}<span v-if="info.server?.created" class="when">{{ fmtWhen(info.server.created) }}</span></div>
        <div class="lc">{{ info.server?.comment ? t("{owner} 强制加了锁：「{comment}」。你在这个工作副本里的锁已经失效（svn 标为 T）。", { owner: info.server?.owner ?? t('别人'), comment: info.server.comment }) : t("{owner} 强制加了锁。你在这个工作副本里的锁已经失效（svn 标为 T）。", { owner: info.server?.owner ?? t('别人') }) }}</div>
        <div class="lh">{{ t("你的本地改动还在。提交前需要对方解锁，或者先和对方商量谁来改。") }}</div>
        <div class="acts"><Btn variant="out" size="xs" @click="files.queryLock(wc, item.path, true)"><RefreshCw class="ic sm" />{{ t("重新查询") }}</Btn></div>
      </div>
    </div>
    <div v-else-if="info && info.state === 'broken'" class="lockcard lost">
      <LockKeyhole class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ t("你的锁已被打破") }}</div>
        <div class="lc">{{ t("服务器上已经没有这把锁了（svn 标为 B），可能是有人强制解了锁。") }}</div>
        <div class="lh">{{ t("现在别人可以加锁和提交它。要继续独占修改，请重新加锁。") }}</div>
        <div class="acts"><Btn variant="ton" size="xs" @click="actions.lock([item.path])"><Lock class="ic sm" />{{ t("重新加锁…") }}</Btn></div>
      </div>
    </div>
    <!-- 自己的锁 -->
    <div v-else-if="item.locked || info?.state === 'mine'" class="lockcard mine">
      <Lock class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ t("你加的锁") }}<span v-if="mineLock?.created" class="when">{{ fmtWhen(mineLock.created) }}</span></div>
        <div v-if="mineLock?.comment" class="lc">{{ t("「{text}」", { text: mineLock.comment }) }}</div>
        <div class="lh">{{ t("提交这个文件时会自动解锁。") }}</div>
        <div class="acts"><Btn variant="out" size="xs" @click="actions.unlock([item.path])"><LockOpen class="ic sm" />{{ t("解锁") }}</Btn></div>
      </div>
    </div>
    <div v-else-if="entry?.phase === 'loading'" class="lockcard q"><LoaderCircle class="lki" /><span>{{ t("正在向服务器查询锁…") }}</span></div>
    <div v-else-if="entry?.phase === 'error'" class="lockcard fail">
      <CircleAlert class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ t("没能查询锁") }}</div>
        <div class="lc">{{ entry.error }}</div>
        <div class="acts"><Btn variant="out" size="xs" @click="files.queryLock(wc, item.path, true)"><RefreshCw class="ic sm" />{{ t("重试") }}</Btn></div>
      </div>
    </div>
    <!-- 别人的锁 -->
    <div v-else-if="info?.state === 'other'" class="lockcard other">
      <Lock class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ t("{owner} 锁定了这个文件", { owner: info.server?.owner ?? "" }) }}<span v-if="info.server?.created" class="when">{{ fmtWhen(info.server.created) }}</span></div>
        <div v-if="info.server?.comment" class="lc">{{ t("「{text}」", { text: info.server.comment }) }}</div>
        <div class="lh">{{ needsLock ? t('这个文件设置了 svn:needs-lock，在你的磁盘上是只读的。等对方解锁后再加锁修改。') : t('你可以改，但要等对方解锁后才能提交。') }}</div>
        <div class="acts"><Btn variant="out" size="xs" class="red-t" @click="actions.breakLock(item)"><LockOpen class="ic sm" />{{ t("强制解锁…") }}</Btn></div>
      </div>
    </div>
    <!-- 没有锁 / 还没查 -->
    <div v-else :class="['lockcard', { ro: needsLock }]">
      <component :is="needsLock ? Lock : LockOpen" class="lki" />
      <div style="min-width: 0">
        <div class="lt">{{ info?.state === 'none' ? t('服务器上没有锁') : t('还没查询') }}</div>
        <div class="lh">{{ needsLock ? t('设置了 svn:needs-lock，这个文件在磁盘上是只读的。要修改，先加锁：加锁后变为可写，别人不能同时改。') : t('加锁后别人不能提交这个文件，直到你提交或解锁。') }}</div>
        <div class="acts">
          <Btn :variant="needsLock ? 'ton' : 'out'" size="xs" @click="actions.lock([item.path])"><Lock class="ic sm" />{{ needsLock ? t('先加锁再修改…') : t('加锁…') }}</Btn>
          <Btn v-if="!info" variant="out" size="xs" @click="files.queryLock(wc, item.path, true)"><RefreshCw class="ic sm" />{{ t("查询锁状态") }}</Btn>
        </div>
      </div>
    </div>
  </div>
  <div class="sec">
    <div class="sec-h">{{ t("svn 属性") }}<span v-if="changed" class="tag mod xs">{{ t("本地改过") }}</span><span class="sp" />
      <button v-if="propsEditable" class="link-btn" type="button" @click="emit('tab', 'props')">{{ propList.length ? t('编辑') : t('添加') }}</button>
    </div>
    <div v-if="!propList.length" class="none-t">{{ t("没有 svn 属性") }}</div>
    <div v-else class="props">
      <div v-for="p in propList" :key="p.name" :class="['pr', { chg: changed && ['svn:ignore', 'svn:global-ignores', 'svn:externals'].includes(p.name) && item.kind === 'dir' }]"><span class="pk" :title="p.name">{{ p.name }}</span><span class="pv">{{ p.value }}</span></div>
    </div>
  </div>
</template>

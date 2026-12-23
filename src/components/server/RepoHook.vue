<script setup lang="ts">
import { computed, watch } from "vue";
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRouter, type RouteLocationNormalized } from "vue-router";
import "../../styles/hooks.css";
import { useHooksStore } from "../../stores/hooks";
import { useServerStore } from "../../stores/server";
import { isHook } from "../../utils/hookForm";
import SvSkeleton from "./SvSkeleton.vue";
import HookDialogs from "./hooks/HookDialogs.vue";
import HookTree from "./hooks/HookTree.vue";
import HookFormPane from "./hooks/HookFormPane.vue";
import HookOverviewPane from "./hooks/HookOverviewPane.vue";
import HookSimPane from "./hooks/HookSimPane.vue";
import ScriptEditor from "./hooks/ScriptEditor.vue";

const sv = useServerStore();
const h = useHooksStore();
const router = useRouter();
watch(() => sv.curRepo, () => void h.load(), { immediate: true });

// Another repository, another node, another page: unsaved work is asked about first.
const guard = (to: RouteLocationNormalized) => h.mayLeave(() => void router.push(to.fullPath));
onBeforeRouteLeave(guard);
onBeforeRouteUpdate(guard);

const pane = computed(() => (h.sim ? HookSimPane : !h.sel ? HookOverviewPane : !h.script && isHook(h.sel) ? HookFormPane : ScriptEditor));
</script>

<template>
  <template v-if="!h.files && !h.filesError">
    <div class="paper hk-reg"><div class="hk-scroll"><SvSkeleton kind="hook" /></div></div>
    <div class="paper hk-pane"><SvSkeleton kind="hook-chain" /></div>
  </template>
  <template v-else>
    <HookTree v-if="h.rail" />
    <component :is="pane" :key="`${sv.curRepo}:${h.sim ? 'sim' : h.sel}`" />
  </template>
  <HookDialogs />
</template>

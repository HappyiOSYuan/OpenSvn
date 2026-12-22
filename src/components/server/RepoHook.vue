<script setup lang="ts">
import { computed, watch } from "vue";
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRouter, type RouteLocationNormalized } from "vue-router";
import "../../styles/hooks.css";
import { useHooksStore } from "../../stores/hooks";
import { useServerStore } from "../../stores/server";
import SvSkeleton from "./SvSkeleton.vue";
import HookDialogs from "./hooks/HookDialogs.vue";
import HookTree from "./hooks/HookTree.vue";
import PostCommitPane from "./hooks/PostCommitPane.vue";
import PreCommitPane from "./hooks/PreCommitPane.vue";
import ScriptEditor from "./hooks/ScriptEditor.vue";

const sv = useServerStore();
const h = useHooksStore();
const router = useRouter();
watch(() => sv.curRepo, () => void h.load(), { immediate: true });

// Another repository, another node, another page: unsaved work is asked about first.
const guard = (to: RouteLocationNormalized) => h.mayLeave(() => void router.push(to.fullPath));
onBeforeRouteLeave(guard);
onBeforeRouteUpdate(guard);

const pane = computed(() => (!h.script && h.sel === "pre-commit" ? PreCommitPane : !h.script && h.sel === "post-commit" ? PostCommitPane : ScriptEditor));
</script>

<template>
  <template v-if="!h.files && !h.filesError">
    <div class="paper hk-reg"><div class="hk-scroll"><SvSkeleton kind="hook" /></div></div>
    <div class="paper hk-pane"><SvSkeleton kind="hook-chain" /></div>
  </template>
  <template v-else>
    <HookTree v-if="h.rail" />
    <component :is="pane" />
  </template>
  <HookDialogs />
</template>

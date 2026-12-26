import { CircleCheck, RotateCw } from "lucide-vue-next";
import { watch } from "vue";
import { LEVEL, usePodStore } from "../stores/pod";
import { useUpdaterStore } from "../stores/updater";
import { t } from "../i18n";

/**
 * 状态舱里应用更新的两次提醒（最低一级的结果条目，不弹窗）：
 * 1. 下载好的那一刻，每个版本一次，8 秒后退回空闲；
 * 2. 点过「重启」被有操作在进行拦下，操作完成后一次（不自动消失，不自动重启）。
 * 有工作副本任务时它们排在任务后面；设置页、欢迎页（状态舱不画的页面）不出现。
 */
export function useUpdatePod() {
  const pod = usePodStore();
  const up = useUpdaterStore();
  const reminded = new Set<string>();

  const idOf = (v: string) => `update-ready:${v}`;

  function remindReady() {
    const s = up.state;
    if (s.kind !== "ready" || reminded.has(s.version) || pod.page === "hidden") return;
    reminded.add(s.version);
    pod.add(LEVEL.result, "info", {
      id: idOf(s.version),
      wcPath: null,
      icon: RotateCw,
      title: () => t("OpenSvn {version} 已下载好", { version: s.version }),
      sub: () => t("重启后生效"),
      closable: true,
      ttl: 8000,
      buttons: [
        { label: () => t("更新说明"), kind: "link", run: () => (pod.clear(idOf(s.version)), up.openPanel()) },
        { label: () => t("重启更新"), kind: "primary", icon: RotateCw, run: () => (pod.clear(idOf(s.version)), void up.restart()) },
      ],
    });
  }
  watch(() => [up.state.kind, (up.state as { version?: string }).version, pod.page] as const, remindReady, { immediate: true });

  // 被拦下的重启：忙完后提醒一次
  let unsaved = false;
  watch(() => up.busyOp?.unsaved, (v) => v !== undefined && (unsaved = v), { immediate: true });
  watch(() => up.busyOp && !up.busyOp.unsaved, (v) => v && (unsaved = false));
  watch(
    () => up.busyOp === null,
    async (idle) => {
      if (!idle || !up.blocked || up.state.kind !== "ready") return;
      const version = up.state.version;
      // 等刚结束的操作把它的结果条目放进来
      await new Promise((r) => window.setTimeout(r, 120));
      if (up.state.kind !== "ready" || up.busyOp) return;
      const done = pod.entries
        .filter((e) => e.level !== LEVEL.task && !e.id.startsWith("update-"))
        .sort((a, b) => b.seq - a.seq)[0];
      const id = "update-after";
      up.blocked = false;
      pod.add(LEVEL.result, "ok", {
        id,
        wcPath: null,
        icon: CircleCheck,
        title: unsaved ? () => t("改动处理完了，可以重启更新了") : done ? () => t("{done}，可以重启更新了", { done: done.title }) : () => t("操作完成，可以重启更新了"),
        sub: () => t("更新到 {version}", { version }),
        buttons: [
          { label: () => t("稍后"), kind: "secondary", run: () => pod.clear(id) },
          { label: () => t("重启更新"), kind: "primary", icon: RotateCw, run: () => (pod.clear(id), void up.restart()) },
        ],
      });
    },
  );
}

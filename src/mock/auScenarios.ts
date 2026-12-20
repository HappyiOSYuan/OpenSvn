// Demo scenarios of app updates (npm run dev:mock, ?scenario=au-...): sidebar capsule, notes panel, failures, restart guard, settings.
import type { Router } from "vue-router";
import { usePodStore } from "../stores/pod";
import { useUpdaterStore } from "../stores/updater";
import { auDemo } from "./updateMock";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (name: string, board: string): S[] => [
  { name, board },
  { name: `${name}-dark`, board: `${board}（深色）`, theme: "dark" },
  { name: `${name}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
];
export const auScenarios: S[] = [
  ...b("au-side-idle", "应用更新：没有新版，侧栏没有胶囊"),
  ...b("au-side-avail", "应用更新：侧栏有新版（只提醒）"),
  ...b("au-side-dl", "应用更新：侧栏下载中"),
  ...b("au-side-ready", "应用更新：侧栏可重启"),
  ...b("au-side-ready-pod", "应用更新：下载好，状态舱提醒一次"),
  ...b("au-side-fail", "应用更新：侧栏失败"),
  ...b("au-pan-avail", "应用更新：说明面板，有新版"),
  ...b("au-pan-dl", "应用更新：说明面板，下载中"),
  ...b("au-pan-ready", "应用更新：说明面板，可重启（macOS）"),
  ...b("au-pan-ready-win", "应用更新：说明面板，可重启（Windows）"),
  ...b("au-fail-net", "应用更新：失败，网络"),
  ...b("au-fail-sha", "应用更新：失败，校验"),
  ...b("au-fail-dmg", "应用更新：失败，从磁盘映像运行"),
  ...b("au-fail-dir", "应用更新：失败，应用不在可写位置"),
  ...b("au-fail-win", "应用更新：失败，Windows 需要管理员权限"),
  ...b("au-busy-blocked", "应用更新：正在提交时点重启，被拦下"),
  ...b("au-busy-after", "应用更新：忙完后状态舱提醒重启"),
  ...b("au-set-idle", "应用更新设置：默认"),
  ...b("au-set-checking", "应用更新设置：正在检查"),
  ...b("au-set-latest", "应用更新设置：已是最新"),
  ...b("au-set-found", "应用更新设置：发现新版本（自动下载）"),
  ...b("au-set-found-notify", "应用更新设置：发现新版本（只提醒）"),
  ...b("au-set-failed", "应用更新设置：检查失败"),
  ...b("au-set-off", "应用更新设置：自动检查关闭"),
  ...b("au-set-skipped", "应用更新设置：已跳过某版本"),
];

interface Ctx {
  waitFor: (cond: () => unknown, ms?: number) => Promise<void>;
  sleep: (ms: number) => Promise<unknown>;
  path: string;
  name: string;
}

export async function runAuScenario(_router: Router, ctx: Ctx): Promise<boolean> {
  if (!ctx.name.startsWith("au-")) return false;
  const id = ctx.name.slice(3);
  const up = useUpdaterStore();
  const pod = usePodStore();
  await ctx.waitFor(() => up.current);
  const quietPod = () => pod.clear(`update-ready:${up.version}`);

  if (id.startsWith("set-")) {
    if (id === "set-checking") up.manualChecking = true;
    else if (id === "set-latest") up.manualResult = "latest";
    else if (id === "set-found" || id === "set-found-notify") up.manualResult = "found";
    else if (id === "set-failed") up.manualResult = "failed";
    await ctx.waitFor(() => document.getElementById("st-au"));
    await ctx.sleep(60);
    document.getElementById("st-au")?.scrollIntoView({ block: "start" });
    return true;
  }
  if (id.startsWith("side-") && id !== "side-ready-pod") await ctx.sleep(80), quietPod();
  if (id.startsWith("pan-") || id.startsWith("fail-")) {
    await ctx.sleep(80);
    quietPod();
    up.openPanel();
  }
  if (id === "busy-blocked" || id === "busy-after") {
    pod.freeze(true);
    const task = pod.task({ id: "mock-commit", wcPath: ctx.path, title: "正在提交", sub: "3 / 12 个文件", progress: 25, sideText: "正在提交…" });
    auDemo.busy = true;
    await ctx.sleep(80);
    quietPod();
    up.openPanel();
    await ctx.sleep(120);
    if (id === "busy-after") {
      up.blocked = true;
      up.closePanel();
      pod.freeze(false);
      await ctx.sleep(300);
      pod.clear(task);
      auDemo.busy = false;
      pod.result({ id: "mock-commit-done", wcPath: ctx.path, tone: "ok", title: "已提交 r4827" });
    }
  }
  return true;
}

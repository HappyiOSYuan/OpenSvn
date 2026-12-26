import { defineStore } from "pinia";
import { computed, reactive, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { svnRelocate, svnRelocateCheck, toCommandError } from "../api/svn";
import type { RelocateCheck } from "../api/types";
import { usePodStore } from "./pod";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useUptoStore } from "./upto";
import { t } from "../i18n";

/** 连不上服务器的错误码（更新、切换、提交、取日志）：这时给「修改服务器地址…」。 */
export const UNREACH_RE = /E170013|E731001|E670008/;

/** 服务器地址变了（after-commit handoff 6）：校验新地址是同一个仓库，再对工作副本和同一台服务器上的其他工作副本 svn relocate。 */
export const useRelocateStore = defineStore("relocate", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();

  const dlg = reactive({
    open: false,
    /** The working copy being changed (not always the current one). */
    path: "",
    busy: false,
    text: "",
    phase: "idle" as "idle" | "checking" | "ok" | "mismatch" | "unreach",
    check: null as RelocateCheck | null,
    error: "",
    /** 勾选要一起改的其他工作副本。 */
    picked: [] as string[],
  });
  const oldUrl = computed(() => ws.list.find((w) => w.path === dlg.path)?.url ?? "");
  const changed = computed(() => dlg.text.trim() !== "" && dlg.text.trim() !== oldUrl.value);
  const canRun = computed(() => dlg.phase === "ok" && !!dlg.check?.can_relocate && !dlg.busy);
  const count = computed(() => 1 + dlg.picked.length);
  const command = computed(() => `svn relocate ${oldUrl.value} ${dlg.text.trim()}`);

  let timer = 0;
  let seq = 0;
  function open(path: string | null = ws.currentPath) {
    if (!path) return;
    dlg.path = path;
    Object.assign(dlg, { open: true, busy: false, text: oldUrl.value, phase: "idle", check: null, error: "", picked: [] });
  }
  function close() {
    if (dlg.busy) return;
    window.clearTimeout(timer);
    seq++;
    dlg.open = false;
  }
  watch(
    () => dlg.text,
    () => {
      window.clearTimeout(timer);
      if (!dlg.open) return;
      seq++;
      dlg.check = null;
      dlg.error = "";
      if (!changed.value) {
        dlg.phase = "idle";
        return;
      }
      dlg.phase = "checking";
      timer = window.setTimeout(() => void runCheck(), 500);
    },
  );
  async function runCheck() {
    const p = dlg.path;
    const url = dlg.text.trim();
    if (!p || !url) return;
    const my = ++seq;
    dlg.phase = "checking";
    try {
      const r = await runWithAuth((c) => svnRelocateCheck(p, url, c));
      if (my !== seq || !dlg.open) return;
      dlg.check = r;
      dlg.phase = r.same_repository ? "ok" : "mismatch";
      dlg.picked = r.same_repository ? r.others.filter((o) => o.uuid_match).map((o) => o.path) : [];
    } catch (e) {
      if (my !== seq || !dlg.open) return;
      const err = toCommandError(e);
      if (err.kind === "uuid_mismatch") {
        dlg.phase = "mismatch";
        return;
      }
      dlg.phase = "unreach";
      dlg.error = err.message;
    }
  }
  function togglePick(path: string) {
    dlg.picked = dlg.picked.includes(path) ? dlg.picked.filter((x) => x !== path) : [...dlg.picked, path];
  }

  async function run() {
    const p = dlg.path;
    if (!p || !canRun.value) return;
    const url = dlg.text.trim();
    const others = [...dlg.picked];
    dlg.busy = true;
    const n = 1 + others.length;
    const host = (() => {
      try {
        return new URL(url).host;
      } catch {
        return url;
      }
    })();
    const id = `relocate:${p}`;
    pod.task({ id, wcPath: p, title: () => t("正在改为新地址"), sub: () => t("svn relocate，{n} 个工作副本", { n }), sideText: () => t("正在改地址…"), progress: null });
    try {
      const r = await runWithAuth((c) => svnRelocate(p, url, others, c));
      pod.clear(id);
      dlg.open = false;
      dlg.busy = false;
      const bad = r.outcomes.filter((o) => !o.ok);
      await ws.load();
      // Another working copy than the one on screen: leave it unread, and say so where it shows.
      const at = p === ws.currentPath ? p : null;
      if (at) await wc.refresh(p);
      void useUptoStore().refreshPinned(p);
      if (bad.length) {
        pod.result({ wcPath: at, tone: "warn", persistent: true, title: () => t("{n} 个工作副本没能改成新地址", { n: bad.length }), sub: bad[0].error?.message.split("\n")[0] ?? bad[0].path });
      } else {
        pod.result({ wcPath: at, tone: "ok", ttl: 6000, title: () => t("已改为新地址"), sub: () => t("{host}，{n} 个工作副本，文件都没有变", { host, n }), buttons: [{ label: () => t("现在更新"), kind: "link", run: () => void wc.runUpdate(p) }] });
      }
    } catch (e) {
      pod.clear(id);
      dlg.busy = false;
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      if (err.kind === "uuid_mismatch") {
        dlg.phase = "mismatch";
        return;
      }
      dlg.open = false;
      pod.result({ wcPath: p === ws.currentPath ? p : null, tone: "err", persistent: true, title: () => t("没能改成新地址"), sub: err.message.split("\n")[0] });
    }
  }

  return { dlg, oldUrl, changed, canRun, count, command, open, close, runCheck, togglePick, run };
});

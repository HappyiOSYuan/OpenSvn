import { defineStore } from "pinia";
import { ref } from "vue";
import { onInstallLog, svnDetect, svnInstallBrew, toCommandError, type SvnDetection } from "../api/svn";
import type { InstallLogLine } from "../api/types";
import { t } from "../i18n";

export const useSvnStore = defineStore("svn", () => {
  const detection = ref<SvnDetection | null>(null);
  // Starts true: the wizard shows its "checking" card until the first detection settles.
  const detecting = ref(true);
  const error = ref("");

  async function detect() {
    detecting.value = true;
    error.value = "";
    try {
      detection.value = await svnDetect();
    } catch (e) {
      error.value = toCommandError(e).message;
      detection.value = null;
    } finally {
      detecting.value = false;
    }
    return detection.value;
  }

  function apply(result: SvnDetection) {
    detection.value = result;
  }

  // ---- one-click brew install (wizard) ----
  const installPhase = ref<"idle" | "running" | "failed">("idle");
  const installLog = ref<InstallLogLine[]>([]);
  const installExit = ref<number | null>(null);

  /** Runs `brew install subversion`; resolves with the exit code (0 = success). */
  async function startInstall(): Promise<number | null> {
    installPhase.value = "running";
    installLog.value = [{ stream: "stdout", line: "$ brew install subversion" }];
    installExit.value = null;
    const off = await onInstallLog((l) => installLog.value.push(l));
    try {
      const code = await svnInstallBrew();
      installExit.value = code;
      if (code === 0) installPhase.value = "idle";
      else {
        installLog.value.push({ stream: "stderr", line: t("进程退出码：{code}", { code: code ?? t("未知") }) });
        installPhase.value = "failed";
      }
      return code;
    } catch (e) {
      installLog.value.push({ stream: "stderr", line: toCommandError(e).message });
      installPhase.value = "failed";
      return null;
    } finally {
      off();
    }
  }

  function resetInstall() {
    installPhase.value = "idle";
  }

  return { detection, detecting, error, detect, apply, installPhase, installLog, installExit, startInstall, resetInstall };
});

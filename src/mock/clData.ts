import type { SvnStatus } from "../api/types";
import * as fx from "./fixtures";

/** Scenarios of the change groups (cl-), the commit scope (ci-) and the stash (st-). */
export const isClBoard = (name: string) => /^(cl|ci|st)-/.test(name);

const plain = (path: string, status: string, changelist: string | null = null): SvnStatus => ({
  path,
  status,
  status_code: status,
  prop_status: "none",
  locked: false,
  history: false,
  switched: false,
  changelist,
  conflict_files: [],
});

const SRC = "src/modules/settlement";
export const G_FEE = "重构费率计算";
export const G_REFUND = "退款对账任务";
const F_PROD = "src/main/resources/application-prod.yml";
const F_POM = "pom.xml";
const F_CTRL = `${SRC}/controller/SettlementController.java`;
const F_JOB = `${SRC}/job/RefundReconcileJob.java`;
const F_JOBT = `src/test/java/settlement/job/RefundReconcileJobTest.java`;
const F_DIR = `${SRC}/config`;

/** The groups of the design: two with files, the third (接口联调) is local only until used. */
export function clStatus(name: string): SvnStatus[] {
  const conflict = { ...plain(fx.F_CONFLICT, "conflicted", G_REFUND), conflict_files: [`${fx.F_CONFLICT}.mine`, `${fx.F_CONFLICT}.r4820`, `${fx.F_CONFLICT}.r4821`], conflict_kind: "text" as const, conflict_kinds: ["text" as const] } as SvnStatus;
  const fee = [plain(fx.F_CLEARING, "modified", G_FEE), plain(fx.F_RATE, "modified", G_FEE), plain(fx.F_MAPPER, "modified", G_FEE), plain(F_PROD, "modified", G_FEE), plain(F_CTRL, "modified", G_FEE)];
  const refund = [plain(fx.F_REFUND, "added", G_REFUND), plain(F_JOB, "modified", G_REFUND), plain(F_JOBT, "modified", G_REFUND)];
  const loose = [plain(F_POM, "modified"), plain(fx.F_UNTRACKED, "unversioned"), plain(fx.F_MISSING, "missing"), { ...plain(F_DIR, "normal"), prop_status: "modified", kind: "dir" as const } as SvnStatus];
  const base = name.startsWith("cl-status") ? [...fee.map((x) => ({ ...x, changelist: null })), ...refund.map((x) => ({ ...x, changelist: null })), conflict, ...loose] : [conflict, ...fee, ...refund, ...loose];
  switch (name) {
    case "cl-none":
    case "cl-new-drop":
    case "cl-drag-new":
      return base.map((x) => ({ ...x, changelist: null }));
    case "cl-groups":
    case "cl-status":
    case "cl-fold":
    case "cl-search":
    case "cl-multi":
      return base;
    case "ci-group-only-conf":
      return base.filter((x) => x.path === fx.F_CONFLICT || x.changelist !== G_REFUND || x.status === "conflicted");
    case "ci-group-left":
      return base;
    default:
      return base;
  }
}

/** Groups that exist only on this computer. */
export function clEmpty(name: string): string[] {
  switch (name) {
    case "cl-new-empty":
    case "cl-groups":
    case "cl-fold":
      return ["接口联调"];
    default:
      return [];
  }
}
export const clStashes = (name: string) => name !== "st-empty" && name !== "cl-none";

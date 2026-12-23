// Demo data of the repository browser (npm run dev:mock, ?scenario=rb-...). Names follow DesignMockups/repo-browser/rb-data.js.
// One in-memory repository per bookmark; mkdir / move / copy / delete / lock really change it so the screens can be driven by hand.
import type { CommandError, RepoBookmark, RepoCat, RepoEntry, RepoInfo, SvnLogEntry } from "../api/types";
import { workspaces } from "./fixtures";

export const isRb = (n: string) => n.startsWith("rb-");

const day = (daysAgo: number, h: number, m: number) => {
  const d = new Date();
  d.setHours(h, m, 0, 0);
  d.setDate(d.getDate() - daysAgo);
  return d.toISOString().replace(/\.\d+Z$/, "Z");
};
const err = (kind: CommandError["kind"], message: string, extra: Partial<CommandError> = {}): CommandError => ({ kind, code: null, message, ...extra });

const ROOT = "https://svn.yunhe-tech.cn/repos/settle-center";
const ROOT2 = "https://svn.yunhe-tech.cn/repos/design-assets";
const ROOT3 = "svn://10.20.8.14:3690/ops-console";

interface Node {
  kind: "dir" | "file";
  rev: number;
  author: string;
  date: string;
  size?: number;
  text?: string;
  mime?: string;
  lock?: { owner: string; comment: string; created: string };
  props?: Record<string, string>;
  kids?: Record<string, Node>;
}
const dir = (rev: number, author: string, date: string, kids: Record<string, Node> = {}, props?: Record<string, string>): Node => ({ kind: "dir", rev, author, date, kids, props });
const file = (rev: number, author: string, date: string, size: number, o: Partial<Node> = {}): Node => ({ kind: "file", rev, author, date, size, ...o });

const FEE = `package com.yunhe.settle.modules.settlement.fee;

import java.math.BigDecimal;
import java.math.RoundingMode;

/**
 * 手续费计算：按渠道阶梯费率取档，金额以分为单位。
 */
public class SettlementFeeCalculator {

    private final FeeRateTable rateTable;

    public SettlementFeeCalculator(FeeRateTable rateTable) {
        this.rateTable = rateTable;
    }

    public long calculate(String channel, long amountFen) {
        if (amountFen <= 0) {
            return 0L;
        }
        BigDecimal rate = rateTable.rateOf(channel, amountFen);
        return BigDecimal.valueOf(amountFen)
                .multiply(rate)
                .setScale(0, RoundingMode.HALF_UP)
                .longValue();
    }

    public long calculateRefund(String channel, long amountFen, boolean returnFee) {
        // 退款是否退还手续费由渠道协议决定
        return returnFee ? calculate(channel, amountFen) : 0L;
    }
}
`;
const README = `# settle-center

电商结算中心。负责按商户分段的批量结算、手续费计算和退款对账。

## 目录

- src/main：服务代码
- docs：对账差异处理流程等
- data：样例数据，只在联调时用
`;
const POM = `<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>com.yunhe.settle</groupId>
  <artifactId>settle-center</artifactId>
  <version>2.6.1-SNAPSHOT</version>
</project>
`;
const EXTERNALS = "^/common-lib/trunk common-lib\n";

function bigText(): string {
  const rows = ["merchant_id,channel,amount_fen,fee_fen,settled_at"];
  for (let i = 0; i < 400; i++) rows.push(`M${String(10000 + i)},${["alipay", "wechat", "unionpay"][i % 3]},${12000 + i * 37},${Math.round((12000 + i * 37) * 0.006)},2026-12-0${(i % 9) + 1}`);
  return rows.join("\n");
}

function build(): Node {
  return dir(4826, "许嘉宁", day(0, 15, 20), {
    branches: dir(4820, "周明浩", day(1, 17, 5), {
      "feature-refund-recon": dir(4820, "周明浩", day(1, 17, 5)),
      "hotfix-2.5.3": dir(4671, "陈思琪", day(18, 10, 2)),
      "release-2.6": dir(4817, "陈思琪", day(1, 11, 20)),
    }),
    tags: dir(4760, "陈思琪", day(8, 9, 30), {
      "v2.5.2": dir(4648, "许嘉宁", day(29, 10, 0)),
      "v2.5.3": dir(4672, "陈思琪", day(18, 14, 1)),
      "v2.6.0": dir(4760, "陈思琪", day(8, 9, 30)),
    }),
    trunk: dir(
      4826,
      "许嘉宁",
      day(0, 15, 20),
      {
        assets: dir(4823, "周明浩", day(0, 11, 37), {
          brand: dir(4611, "高远", day(35, 10, 0), {
            "settle-logo.png": file(4611, "高远", day(35, 10, 0), 190464, { mime: "image/png" }),
            "settle-logo.svg": file(4611, "高远", day(35, 10, 0), 3174, { mime: "image/svg+xml", text: '<svg xmlns="http://www.w3.org/2000/svg" width="160" height="160"><rect width="160" height="160" rx="32" fill="#5b5bd6"/><path d="M40 84l28 28 52-60" stroke="#fff" stroke-width="14" fill="none"/></svg>' }),
          }),
          templates: dir(4823, "周明浩", day(0, 11, 37), {
            "对账报表样例.xlsx": file(4702, "陈思琪", day(17, 15, 0), 19503104, { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }),
            "结算单模板.xlsx": file(4823, "周明浩", day(0, 11, 37), 98304, { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", lock: { owner: "陈思琪", comment: "改结算单格式，先别动", created: day(0, 10, 52) }, props: { "svn:needs-lock": "*" } }),
          }),
        }),
        data: dir(4744, "周明浩", day(11, 16, 0), { "settle-sample-2026.csv": file(4744, "周明浩", day(11, 16, 0), 3565158, { text: bigText() }) }),
        docs: dir(4825, "周明浩", day(0, 14, 48), {
          settlement: dir(4825, "周明浩", day(0, 14, 48), {
            "对账差异处理流程.md": file(4825, "周明浩", day(0, 14, 48), 6348, { text: "# 对账差异处理流程\n\n1. 导出差异报表\n2. 按渠道流水号核对\n3. 差异超过阈值的转人工\n" }),
            "结算规则说明.docx": file(4688, "许嘉宁", day(19, 9, 0), 1258291, { mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document" }),
          }),
          "接入指南.md": file(4702, "林致远", day(17, 10, 20), 10035, { text: README }),
        }),
        libs: dir(4590, "许嘉宁", day(39, 10, 0), { "README.md": file(4590, "许嘉宁", day(39, 10, 0), 412, { text: "外部库说明\n" }) }, { "svn:externals": EXTERNALS }),
        src: dir(4826, "许嘉宁", day(0, 15, 20), {
          main: dir(4826, "许嘉宁", day(0, 15, 20), {
            resources: dir(4826, "许嘉宁", day(0, 15, 20), {
              config: dir(4822, "陈思琪", day(0, 9, 15), { "scheduler.xml": file(4822, "陈思琪", day(0, 9, 15), 2457, { text: "<scheduler>\n  <job name=\"settle\" cron=\"0 0 2 * * ?\"/>\n</scheduler>\n" }) }),
              "application-prod.yml": file(4826, "许嘉宁", day(0, 15, 20), 1945, { text: "settle:\n  batch-size: 800\n  lock: merchant-segment\n" }),
              "application.yml": file(4785, "林致远", day(7, 10, 0), 3379, { text: "server:\n  port: 8081\nsettle:\n  batch-size: 500\n" }),
              "logback.xml": file(4512, "陈思琪", day(50, 10, 0), 2048, { text: "<configuration/>\n" }),
            }),
          }),
          modules: dir(4825, "周明浩", day(0, 14, 48), {
            settlement: dir(
              4825,
              "周明浩",
              day(0, 14, 48),
              {
                api: dir(4803, "林致远", day(4, 10, 0), { "SettlementController.java": file(4803, "林致远", day(4, 10, 0), 7782, { text: "package com.yunhe.settle.api;\n\npublic class SettlementController {}\n" }) }),
                batch: dir(4824, "陈思琪", day(0, 13, 52), {
                  "BatchLockManager.java": file(4824, "陈思琪", day(0, 13, 52), 3994, { text: "package com.yunhe.settle.batch;\n\npublic class BatchLockManager {}\n" }),
                  "MerchantSegment.java": file(4824, "陈思琪", day(0, 13, 52), 614, { text: "package com.yunhe.settle.batch;\n\npublic class MerchantSegment {}\n" }),
                  "SettleBatchService.java": file(4824, "陈思琪", day(0, 13, 52), 11468, { text: "package com.yunhe.settle.batch;\n\npublic class SettleBatchService {}\n" }),
                }),
                clearing: dir(4819, "周明浩", day(1, 16, 2), { "ClearingRuleService.java": file(4819, "周明浩", day(1, 16, 2), 9011, { text: "package com.yunhe.settle.clearing;\n\npublic class ClearingRuleService {}\n" }) }),
                fee: dir(4821, "林致远", day(1, 18, 40), {
                  table: dir(4821, "林致远", day(1, 18, 40), { "FeeRateTable.java": file(4821, "林致远", day(1, 18, 40), 2253, { text: "package com.yunhe.settle.modules.settlement.fee;\n\npublic class FeeRateTable {}\n" }) }),
                  "FeeRuleTemplate.java": file(4790, "周明浩", day(7, 10, 0), 1434, { text: "package com.yunhe.settle.modules.settlement.fee;\n\npublic class FeeRuleTemplate {}\n" }),
                  "SettlementFeeCalculator.java": file(4821, "林致远", day(1, 18, 40), FEE.length, { text: FEE }),
                }),
                refund: dir(4825, "周明浩", day(0, 14, 48), {
                  "RefundDiffExporter.java": file(4825, "周明浩", day(0, 14, 48), 5222, { text: "package com.yunhe.settle.refund;\n\npublic class RefundDiffExporter {}\n" }),
                  "RefundRetryPolicy.java": file(4812, "陈思琪", day(3, 10, 0), 1741, { text: "package com.yunhe.settle.refund;\n\npublic class RefundRetryPolicy {}\n" }),
                }),
              },
              { "svn:mergeinfo": "/branches/release-2.6:4701-4815\n/branches/feature-refund-recon:4790-4820\n/branches/hotfix-2.5.3:4660-4671\n/branches/old-fee:4500-4600" },
            ),
          }),
        }),
        "README.md": file(4702, "林致远", day(17, 10, 20), README.length, { text: README }),
        "pom.xml": file(4798, "陈思琪", day(4, 10, 0), POM.length, { text: POM }),
      },
      { "svn:ignore": "target\n*.iml\n.idea" },
    ),
  });
}

function buildDesign(): Node {
  return dir(1186, "高远", day(0, 10, 40), {
    品牌: dir(1180, "高远", day(1, 19, 12), { "结算中心 Logo.png": file(1180, "高远", day(1, 19, 12), 190464, { mime: "image/png" }) }),
    图标: dir(1186, "高远", day(0, 10, 40)),
    "素材规范.pdf": file(1102, "许嘉宁", day(23, 10, 0), 2936012, { mime: "application/pdf" }),
  });
}

/** A directory with thousands of entries (virtual scrolling). */
function buildBig(): Node {
  const kids: Record<string, Node> = {};
  for (let i = 0; i < 5000; i++) kids[`report-${String(i).padStart(4, "0")}.csv`] = file(3000 + (i % 300), ["许嘉宁", "周明浩", "陈思琪"][i % 3], day(i % 40, 10, i % 60), 1024 + i * 13, { text: "id,value\n1,2\n" });
  return dir(3310, "许嘉宁", day(0, 9, 0), { exports: dir(3310, "许嘉宁", day(0, 9, 0), kids), docs: dir(3200, "周明浩", day(3, 9, 0), { "README.md": file(3200, "周明浩", day(3, 9, 0), 20, { text: "ops\n" }) }) });
}

const repos: Record<string, { root: string; tree: Node; head: number; log: { r: number; who: string; day: number; m: string }[] }> = {};
let me = "林致远";
export function rbReset(scenario = "") {
  repos[ROOT] = { root: ROOT, tree: build(), head: 4826, log: LOG.map((x) => ({ ...x })) };
  repos[ROOT2] = { root: ROOT2, tree: buildDesign(), head: 1186, log: [{ r: 1186, who: "高远", day: 0, m: "补图标目录" }, { r: 1180, who: "高远", day: 1, m: "更新结算中心 Logo" }] };
  repos[ROOT3] = { root: ROOT3, tree: buildBig(), head: 3310, log: [{ r: 3310, who: "许嘉宁", day: 0, m: "每日导出" }, { r: 3200, who: "周明浩", day: 3, m: "补 README" }] };
  me = "林致远";
  locked.clear();
  if (scenario === "rb-lock-other") void 0;
}
const LOG = [
  { r: 4826, who: "许嘉宁", day: 0, m: "生产环境结算批量从 500 调到 800，配合按商户分段加锁" },
  { r: 4825, who: "周明浩", day: 0, m: "退款对账差异报表增加渠道流水号列" },
  { r: 4824, who: "陈思琪", day: 0, m: "结算批次锁改为按商户分段，修复大商户夜间批次超时" },
  { r: 4822, who: "陈思琪", day: 0, m: "删除旧的 OldBatchTaskRunner，统一走新调度" },
  { r: 4821, who: "林致远", day: 1, m: "手续费计算接入渠道阶梯费率（第一步：抽出 FeeRateTable）" },
  { r: 4790, who: "周明浩", day: 7, m: "新建手续费模块 fee，搬入 SettlementFeeCalculator" },
  { r: 4760, who: "陈思琪", day: 8, m: "发布 v2.6.0" },
  { r: 4702, who: "林致远", day: 17, m: "补充接入指南和对账报表样例" },
  { r: 4700, who: "周明浩", day: 18, m: "整理 docs 目录" },
];
const locked = new Set<string>();
const deleted: { rel: string; node: Node; parent: string; name: string }[] = [];
rbReset();

function repoOf(url: string) {
  const root = [ROOT, ROOT2, ROOT3].find((r) => url === r || url.startsWith(`${r}/`));
  if (!root) throw err("not_found", `svn: E170000: URL '${url}' doesn't exist`);
  const rel = decodeURIComponent(url.slice(root.length)).replace(/^\/+|\/+$/g, "");
  return { repo: repos[root], rel };
}
function nodeAt(tree: Node, rel: string): Node | null {
  let cur: Node = tree;
  for (const part of rel.split("/").filter(Boolean)) {
    const next = cur.kids?.[part];
    if (!next) return null;
    cur = next;
  }
  return cur;
}
const toEntry = (base: string, name: string, n: Node): RepoEntry => ({ name, kind: n.kind, url: `${base}/${encodeURIComponent(name)}`, size: n.kind === "file" ? (n.size ?? 0) : null, rev: n.rev, author: n.author, date: n.date, lock: n.lock ?? null });

/** A past view (r4700): the fee module does not exist yet and OldBatchTaskRunner is still in batch. */
function pastNode(node: Node, rel: string, rev: number): Node | null {
  if (rev >= 4826) return node;
  const clone = (n: Node): Node => ({ ...n, kids: n.kids ? Object.fromEntries(Object.entries(n.kids).map(([k, v]) => [k, clone(v)])) : undefined });
  const t = clone(node);
  const batch = nodeAt(t, "trunk/src/modules/settlement/batch");
  if (batch?.kids) batch.kids["OldBatchTaskRunner.java"] = file(4512, "周明浩", day(50, 10, 0), 6963, { text: "package com.yunhe.settle.batch;\n\npublic class OldBatchTaskRunner {}\n" });
  const st = nodeAt(t, "trunk/src/modules/settlement");
  if (st?.kids && rev < 4790) delete st.kids.fee;
  return nodeAt(t, rel);
}

const stampOf = (repo: { head: number }) => ({ rev: ++repo.head, author: me, date: new Date().toISOString().replace(/\.\d+Z$/, "Z") });
function addLog(repo: { log: { r: number; who: string; day: number; m: string }[] }, r: number, m: string) {
  repo.log.unshift({ r, who: me, day: 0, m });
}

export interface RbEnv {
  scenario: string;
  sleep: (ms: number) => Promise<unknown>;
  never: () => Promise<never>;
  emit: (event: string, payload: unknown) => Promise<void>;
  workspacePath: string;
}

function bookmarks(env: RbEnv): RepoBookmark[] {
  const hidden = env.scenario === "rb-bm-hidden";
  const list: RepoBookmark[] = [
    { id: ROOT, url: ROOT, start: "trunk", start_url: `${ROOT}/trunk`, name: "settle-center", source: "workspace", hidden: false, uuid: "a1", workspaces: [{ path: workspaces[0].path, name: workspaces[0].name }] },
    { id: "svn://repo.internal/commerce/member-points", url: "svn://repo.internal/commerce/member-points", start: "branches/release-3.9", start_url: "", name: "member-points", source: "workspace", hidden, uuid: "a2", workspaces: [{ path: workspaces[1].path, name: workspaces[1].name }] },
    { id: ROOT2, url: ROOT2, start: "", start_url: ROOT2, name: "设计素材", source: "manual", hidden: false, uuid: "a3", workspaces: [] },
    { id: ROOT3, url: ROOT3, start: "", start_url: ROOT3, name: "ops-console", source: "manual", hidden: false, uuid: "a4", workspaces: [] },
  ];
  if (env.scenario === "rb-bm-empty") return [];
  return list.map((b) => ({ ...b, ...(extraNames[b.id] ? { name: extraNames[b.id] } : {}), ...(movedUrls[b.id] ? { url: movedUrls[b.id] } : {}) }));
}
const extraNames: Record<string, string> = {};
const movedUrls: Record<string, string> = {};
const hiddenIds = new Set<string>();
const removed = new Set<string>();

const info = (repo: { root: string; head: number }, url: string, node: Node, rev: number | null): RepoInfo => ({
  url,
  root: repo.root,
  uuid: "00000000-0000-0000-0000-000000000001",
  kind: node.kind,
  relative_url: `^/${url.slice(repo.root.length + 1)}`,
  revision: rev ?? repo.head,
  last_changed_revision: node.rev,
  last_changed_author: node.author,
  last_changed_date: node.date,
  size: node.kind === "file" ? (node.size ?? 0) : null,
  lock: node.lock ?? null,
});

const SLOW = (env: RbEnv) => env.scenario.startsWith("rb-loading") || env.scenario === "rb-sk";

export function rbMock(cmd: string, a: Record<string, any>, env: RbEnv): unknown | Promise<unknown> {
  switch (cmd) {
    case "repo_bookmarks_list":
      return bookmarks(env)
        .filter((b) => !removed.has(b.id))
        .map((b) => ({ ...b, hidden: b.hidden || hiddenIds.has(b.id) }));
    case "repo_bookmark_add": {
      const url = String(a.url).replace(/\/+$/, "");
      const { repo } = repoOf(url);
      return { bookmark: { id: repo.root, url: repo.root, start: "", start_url: repo.root, name: a.name || repo.root.split("/").pop(), source: "manual", hidden: false, uuid: "x", workspaces: [] }, existed: false };
    }
    case "repo_bookmark_set_url": {
      const url = String(a.url).replace(/\/+$/, "");
      const b = bookmarks(env).find((x) => x.id === a.id);
      if (!b) throw err("not_found", "没有这个书签");
      if (/other-repo/.test(url)) throw err("other", "这个地址上是另一个仓库，没有修改。要看它请新添加一个书签。");
      movedUrls[b.id] = url;
      return { ...b, url };
    }
    case "repo_bookmark_rename":
      extraNames[String(a.id)] = String(a.name);
      return null;
    case "repo_bookmark_remove":
      removed.add(String(a.id));
      return null;
    case "repo_bookmark_hide":
      hiddenIds.add(String(a.id));
      return null;
    case "repo_bookmark_unhide":
      hiddenIds.delete(String(a.id));
      return null;
    case "repo_info": {
      const { repo, rel } = repoOf(String(a.url));
      const n = nodeAt(repo.tree, rel);
      if (!n) throw err("not_found", "svn: E170000: URL doesn't exist");
      return info(repo, String(a.url), n, a.rev ?? null);
    }
    case "repo_list": {
      if (!("rev" in a)) return undefined;
      const { repo, rel } = repoOf(String(a.url));
      const run = async () => {
        if (SLOW(env) && !a.rev) await env.sleep(env.scenario === "rb-loading" ? 60_000 : 900);
        else await env.sleep(a.url.endsWith("/trunk") || rel === "" ? 40 : 160);
        if (env.scenario === "rb-err-denied" && rel.startsWith("trunk/src")) throw err("authz_denied", "svn: E170001: Authorization failed");
        const n = a.rev && a.rev < repo.head ? pastNode(repo.tree, rel, a.rev) : nodeAt(repo.tree, rel);
        if (!n || n.kind !== "dir") throw err("not_found", `svn: E170000: URL '${a.url}' doesn't exist`);
        return Object.entries(n.kids ?? {}).map(([name, k]) => toEntry(String(a.url).replace(/\/+$/, ""), name, k));
      };
      return run();
    }
    case "repo_cat": {
      const { repo, rel } = repoOf(String(a.url));
      const n = a.rev && a.rev < repo.head ? pastNode(repo.tree, rel, a.rev) : nodeAt(repo.tree, rel);
      if (!n || n.kind !== "file") throw err("not_found", "svn: E170000: 没有这个文件");
      const base = { mime: n.mime ?? null, size: n.size ?? 0 };
      if (n.mime?.startsWith("image/")) {
        const svg = n.text ?? "";
        const b64 = svg ? btoa(unescape(encodeURIComponent(svg))) : "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        return { kind: "image", ...base, bytes_read: n.size ?? 0, truncated: false, text: null, base64: b64 } satisfies RepoCat;
      }
      if (n.text === undefined) return { kind: "binary", ...base, bytes_read: 0, truncated: false, text: null, base64: null } satisfies RepoCat;
      const max = Number(a.maxBytes ?? 1048576);
      const cut = n.text.length > max;
      return { kind: "text", ...base, bytes_read: Math.min(n.text.length, max), truncated: cut || (n.size ?? 0) > max, text: n.text.slice(0, max), base64: null } satisfies RepoCat;
    }
    case "repo_props": {
      const { repo, rel } = repoOf(String(a.url));
      const n = nodeAt(repo.tree, rel);
      return Object.entries(n?.props ?? {}).map(([name, value]) => ({ name, value }));
    }
    case "repo_log": {
      const { repo, rel } = repoOf(String(a.url));
      const limit = Number(a.limit ?? 20);
      const before = a.rev ?? null;
      if (rel.endsWith("assets/brand/settle-logo.png")) {
        return env.sleep(120).then(() => [
          { revision: 4611, author: "高远", date: day(35, 10, 0), message: "品牌图标换成新版配色", changed_paths: [] },
          { revision: 4380, author: "高远", date: day(110, 9, 40), message: "第一版品牌图标", changed_paths: [] },
        ] as SvnLogEntry[]);
      }
      const list = repo.log.filter((x) => (before ? x.r <= before : true));
      const out: SvnLogEntry[] = [];
      for (let i = 0; i < limit; i++) {
        const x = list[i % Math.max(1, list.length)];
        if (!x) break;
        if (i >= list.length && repo === repos[ROOT]) break;
        out.push({ revision: x.r - (i >= list.length ? 1 : 0), author: x.who, date: day(x.day, 12, 0), message: x.m, changed_paths: [] });
      }
      void rel;
      return env.sleep(120).then(() => out);
    }
    case "repo_blame": {
      const { repo, rel } = repoOf(String(a.url));
      const n = nodeAt(repo.tree, rel);
      if (!n?.text) throw err("other", "svn: E195013: 二进制文件", { kind: "binary" as CommandError["kind"] });
      return n.text
        .split("\n")
        .filter((l, i, arr) => l !== "" || i < arr.length - 1)
        .map((text, i) => ({ line: i + 1, revision: i < 8 ? 4790 : i < 20 ? 4821 : 4824, author: i < 8 ? "周明浩" : i < 20 ? "林致远" : "陈思琪", date: day(i < 8 ? 7 : 1, 12, 0), text }));
    }
    case "repo_mkdir": {
      const { repo, rel } = repoOf(String(a.url));
      return env.sleep(260).then(() => {
        mutateGuard(env, a.message);
        const parent = nodeAt(repo.tree, rel.split("/").slice(0, -1).join("/"));
        const name = rel.split("/").pop() ?? "";
        if (!parent?.kids) throw err("not_found", "svn: E160013: 路径不存在");
        if (parent.kids[name] || env.scenario === "rb-stale") throw err("target_exists", `svn: E160020: 路径 '/${rel}' 已经存在`);
        const s = stampOf(repo);
        parent.kids[name] = dir(s.rev, s.author, s.date);
        addLog(repo, s.rev, String(a.message));
        return { revision: s.rev, urls: [a.url] };
      });
    }
    case "repo_move":
    case "repo_copy": {
      const move = cmd === "repo_move";
      const sources: string[] = move ? a.sources : a.sources;
      const destArg = String(a.dest);
      const { repo, rel: destRel } = repoOf(destArg);
      return env.sleep(320).then(() => {
        mutateGuard(env, a.message);
        const made: string[] = [];
        for (const src of sources) {
          const { rel: sr } = repoOf(src);
          const sn = nodeAt(repo.tree, sr) ?? deleted.find((d) => d.rel === sr)?.node ?? null;
          if (!sn) throw err("not_found", `svn: E160013: '/${sr}' 不存在`);
          const into = !!a.intoDir;
          const targetRel = into ? `${destRel ? `${destRel}/` : ""}${sr.split("/").pop()}` : destRel;
          const parent = nodeAt(repo.tree, targetRel.split("/").slice(0, -1).join("/"));
          const name = targetRel.split("/").pop() ?? "";
          if (!parent?.kids) {
            if (a.parents || a.kind === "branch" || a.kind === "tag") {
              ensure(repo.tree, targetRel.split("/").slice(0, -1).join("/"), repo);
            } else throw err("not_found", "svn: E160013: 目标目录不存在");
          }
          const p2 = nodeAt(repo.tree, targetRel.split("/").slice(0, -1).join("/"))!;
          if (p2.kids![name]) throw err("target_exists", `svn: E160020: 路径 '/${targetRel}' 已经存在`);
          const s = stampOf(repo);
          p2.kids![name] = JSON.parse(JSON.stringify({ ...sn, lock: undefined, rev: s.rev, author: s.author, date: s.date }));
          if (move) {
            const sp = nodeAt(repo.tree, sr.split("/").slice(0, -1).join("/"));
            if (sp?.kids) delete sp.kids[sr.split("/").pop()!];
          }
          made.push(`${repo.root}/${targetRel.split("/").map(encodeURIComponent).join("/")}`);
        }
        const rev = repo.head;
        addLog(repo, rev, String(a.message));
        return { revision: rev, urls: made };
      });
    }
    case "repo_delete": {
      return env.sleep(260).then(() => {
        mutateGuard(env, a.message);
        let repoRef: (typeof repos)[string] | null = null;
        for (const u of a.urls as string[]) {
          const { repo, rel } = repoOf(u);
          repoRef = repo;
          const parent = nodeAt(repo.tree, rel.split("/").slice(0, -1).join("/"));
          const name = rel.split("/").pop() ?? "";
          if (!parent?.kids?.[name]) throw err("not_found", `svn: E160013: '/${rel}' 不存在`);
          deleted.unshift({ rel, node: parent.kids[name], parent: rel.split("/").slice(0, -1).join("/"), name });
          delete parent.kids[name];
        }
        const s = stampOf(repoRef!);
        addLog(repoRef!, s.rev, String(a.message));
        return { revision: s.rev, urls: [] };
      });
    }
    case "repo_lock": {
      const { repo, rel } = repoOf(String(a.url));
      const n = nodeAt(repo.tree, rel);
      return env.sleep(200).then(() => {
        if (!n) throw err("not_found", "svn: E160013: 不存在");
        if (n.lock && n.lock.owner !== me && !a.steal) throw err("locked_by_other", `svn: E160035: 路径已被 ${n.lock.owner} 锁定`, { owner: n.lock.owner, comment: n.lock.comment });
        n.lock = { owner: me, comment: String(a.comment ?? ""), created: new Date().toISOString() };
        return { url: a.url, owner: me };
      });
    }
    case "repo_unlock": {
      const { repo, rel } = repoOf(String(a.url));
      const n = nodeAt(repo.tree, rel);
      return env.sleep(200).then(() => {
        if (!n) throw err("not_found", "svn: E160013: 不存在");
        if (n.lock && n.lock.owner !== me && !a.force) throw err("locked_by_other", `svn: E195013: 锁属于 ${n.lock.owner}`, { owner: n.lock.owner, comment: n.lock.comment });
        delete n.lock;
        return null;
      });
    }
    case "svn_import_preview":
      return env.sleep(240).then(() => ({
        files: 148,
        dirs: 12,
        bytes: 3_460_000,
        top: [
          { name: "src", kind: "dir", files: 96, bytes: 1_900_000 },
          { name: "docs", kind: "dir", files: 41, bytes: 1_200_000 },
          { name: "build.gradle", kind: "file", files: 1, bytes: 2400 },
          { name: "README.md", kind: "file", files: 1, bytes: 1800 },
        ],
        skipped: [
          { rule: "*.o", count: 9, examples: ["build/a.o", "build/b.o"] },
          { rule: ".DS_Store", count: 6, examples: [".DS_Store", "src/.DS_Store"] },
        ],
        skipped_files: 15,
        rules: ["*.o", "*.lo", "*.la", "#*#", ".*.rej", "*.rej", ".*~", "*~", ".#*", ".DS_Store"],
        rules_source: "default",
        no_ignore: !!a.noIgnore,
      }));
    case "svn_import": {
      return (async () => {
        for (let i = 1; i <= 8; i++) {
          await env.emit("svn-progress", { op: "import", line: `Adding  src/File${i}.java`, files_done: i * 18 });
          await env.sleep(env.scenario === "rb-import-run" ? 1500 : 120);
        }
        if (env.scenario === "rb-import-run") return env.never();
        mutateGuard(env, a.message);
        const { repo, rel } = repoOf(String(a.url));
        const parent = nodeAt(repo.tree, rel.split("/").slice(0, -1).join("/"));
        const s = stampOf(repo);
        if (parent?.kids) parent.kids[rel.split("/").pop() ?? "x"] = dir(s.rev, s.author, s.date);
        addLog(repo, s.rev, String(a.message));
        return { revision: s.rev, files: 148 };
      })();
    }
    case "svn_export":
      return (async () => {
        for (let i = 1; i <= 5; i++) {
          await env.emit("svn-progress", { op: "export", line: `A  ${a.dest}/File${i}.java`, files_done: i * 30 });
          await env.sleep(env.scenario === "rb-export-run" ? 1500 : 100);
        }
        if (env.scenario === "rb-export-run") return env.never();
        return { revision: a.rev ?? 4826, files: 150, dest: a.dest };
      })();
    case "svn_set_depth":
      return env.sleep(260).then(() => ({ depth: a.depth, revision: 4826 }));
    default:
      return undefined;
  }
}


function ensure(tree: Node, rel: string, repo: { head: number }) {
  let cur = tree;
  for (const part of rel.split("/").filter(Boolean)) {
    if (!cur.kids) cur.kids = {};
    if (!cur.kids[part]) {
      const s = stampOf(repo);
      cur.kids[part] = dir(s.rev, s.author, s.date);
    }
    cur = cur.kids[part];
  }
}
function mutateGuard(env: RbEnv, message: string) {
  if (env.scenario === "rb-rej-authz" && message) throw err("authz_denied", "svn: E170001: 提交失败（细节如下）：\nsvn: E170001: 在 URL 'https://svn.yunhe-tech.cn/repos/settle-center' 上没有写入权限");
  if (env.scenario === "rb-rej-hook" && message) throw err("hook_rejected", "svn: E165001: 提交被 pre-commit 钩子拒绝", { hook_output: "提交说明需要包含任务编号，例如 SETTLE-1234。\n你写的是：" + message });
}

export const RB_ROOT = ROOT;

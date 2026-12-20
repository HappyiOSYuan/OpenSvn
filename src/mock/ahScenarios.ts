// Demo scenarios of access and history (npm run dev:mock, ?scenario=ah-...). The state ids follow DesignMockups/access-history/index.html?state=.
import type { Router } from "vue-router";
import { useAccessStore } from "../stores/access";
import { useCommitStore } from "../stores/commit";
import { useHistoryStore } from "../stores/history";
import { useUiStore } from "../stores/ui";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { isAh } from "./ahData";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (name: string, board: string): S[] => [
  { name, board },
  { name: `${name}-dark`, board: `${board}（深色）`, theme: "dark" },
  { name: `${name}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
];
export const ahScenarios: S[] = [
  ...b("ah-up-card", "老格式工作副本：升级卡"),
  { name: "ah-up-commit", board: "老格式工作副本：提交页" },
  { name: "ah-up-history", board: "老格式工作副本：历史页" },
  ...b("ah-up-run", "升级中"),
  ...b("ah-up-fail", "升级失败：先用旧版 svn 清理"),
  { name: "ah-up-ok", board: "升级完成" },
  ...b("ah-nw-card", "工作副本比本机 svn 新"),
  ...b("ah-cc-ask", "客户端证书：服务器要求证书"),
  { name: "ah-cc-pick", board: "客户端证书：选好文件" },
  { name: "ah-cc-badpass", board: "客户端证书：口令不对" },
  { name: "ah-cc-nokey", board: "客户端证书：文件里没有私钥" },
  { name: "ah-cc-rej", board: "客户端证书：服务器拒绝（已过期）" },
  ...b("ah-cc-set", "设置：客户端证书列表"),
  { name: "ah-cc-view", board: "设置：查看证书" },
  { name: "ah-cc-rm", board: "设置：删除证书确认" },
  { name: "ah-cc-add", board: "设置：添加证书" },
  { name: "ah-cc-soon", board: "证书快到期的提醒" },
  ...b("ah-ssh-co", "检出：svn+ssh 说明"),
  { name: "ah-ssh-co-https", board: "检出：https 地址没有说明" },
  { name: "ah-ssh-test", board: "检出：测试连接中" },
  { name: "ah-ssh-ok", board: "检出：连接成功" },
  { name: "ah-ssh-fail", board: "检出：连不上" },
  ...b("ah-ssh-host", "ssh：第一次连这台主机"),
  ...b("ah-ssh-changed", "ssh：主机指纹变了"),
  { name: "ah-ssh-nokey", board: "ssh：没有密钥" },
  { name: "ah-ssh-denied", board: "ssh：服务器不认这把密钥" },
  { name: "ah-ssh-agent", board: "ssh：密钥有口令" },
  ...b("ah-ssh-set", "设置：ssh 程序"),
  ...b("ah-hc-off", "历史：没有缓存"),
  { name: "ah-hc-pop", board: "历史缓存弹层" },
  ...b("ah-hc-run", "历史缓存：进行中"),
  { name: "ah-hc-set", board: "设置：历史缓存" },
  ...b("ah-hs-msg", "搜索：说明（本机缓存）"),
  { name: "ah-hs-author", board: "搜索：作者" },
  { name: "ah-hs-path", board: "搜索：路径" },
  { name: "ah-hs-rev", board: "搜索：版本号" },
  { name: "ah-hs-scan", board: "搜索：没有缓存，边读服务器边找" },
  { name: "ah-hs-jump", board: "搜索：跳到版本" },
  { name: "ah-hs-range", board: "搜索：时间范围之外还有结果" },
  { name: "ah-hs-empty", board: "搜索：没有结果" },
  ...b("ah-is-list", "历史：问题单链接"),
  { name: "ah-is-two", board: "历史：详情里有多个问题单" },
  { name: "ah-is-hover", board: "历史：悬停提示" },
  ...b("ah-is-set", "设置：问题单规则"),
  { name: "ah-is-dlg", board: "问题单规则对话框" },
  { name: "ah-is-dlg-new", board: "问题单规则对话框：新建" },
  { name: "ah-is-dlg-custom", board: "问题单规则对话框：自定义正则" },
  { name: "ah-is-dlg-err", board: "问题单规则对话框：正则写错" },
  ...b("ah-is-cmt", "提交页：说明里的问题单号"),
  { name: "ah-is-cmt-none", board: "提交页：没有规则" },
  { name: "ah-is-warn", board: "提交前确认：没写问题单号" },
];

interface H {
  waitFor: (c: () => unknown, ms?: number) => Promise<void>;
  sleep: (ms: number) => Promise<unknown>;
  path: string;
  name: string;
}

export async function runAhScenario(router: Router, h: H): Promise<boolean> {
  if (!isAh(h.name)) return false;
  const n = h.name.replace(/-(dark|small)$/, "");
  const { waitFor, sleep, path } = h;
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const access = useAccessStore();
  const ui = useUiStore();
  const hs = useHistoryStore();
  const cs = useCommitStore();
  const click = (sel: string, text?: string) => {
    const els = [...document.querySelectorAll<HTMLElement>(sel)];
    (text ? els.find((e) => e.textContent?.includes(text)) : els[0])?.click();
  };
  await waitFor(() => ws.currentPath === path);
  const SERVER = "https://svn.yunhe-tech.cn:8443";
  const toSettings = async (section: string) => {
    await router.replace({ path: "/settings", query: { section } });
    await waitFor(() => document.querySelector(`#st-${section}`));
    await sleep(350);
  };
  const toHistory = async () => {
    await router.replace("/history");
    await waitFor(() => document.querySelector(".h2-bar"));
    await sleep(250);
  };
  const search = async (q: string) => {
    await toHistory();
    hs.search = q;
    await sleep(1200);
  };
  const sshUrl = "svn+ssh://svn.yunhe-tech.cn/repos/commerce/settlement/trunk";
  const checkout = async (url: string) => {
    ui.openCheckout();
    ui.checkout.url = url;
    ui.checkout.dest = "/Users/linzhiyuan/Workspace/settlement";
    await sleep(420);
  };

  if (n.startsWith("ah-up-") || n.startsWith("ah-nw-")) {
    await router.replace(n === "ah-up-commit" ? "/commit" : n === "ah-up-history" ? "/history" : "/workspace");
    await waitFor(() => document.querySelector(".ah-fmt"));
    if (n === "ah-up-run" || n === "ah-up-fail" || n === "ah-up-ok") {
      click(".ah-fb .btn", "升级工作副本");
      await sleep(n === "ah-up-run" ? 700 : n === "ah-up-fail" ? 900 : 2600);
    }
    return true;
  }
  if (n.startsWith("ah-cc-")) {
    if (n === "ah-cc-set" || n === "ah-cc-view" || n === "ah-cc-rm" || n === "ah-cc-add") {
      await access.loadCerts();
      await toSettings("certs");
      if (n === "ah-cc-view") click("#st-certs .st-row .btn", "查看");
      if (n === "ah-cc-rm") click("#st-certs .st-row .btn", "移除");
      if (n === "ah-cc-add") click("#st-certs .btn", "添加");
      return true;
    }
    if (n === "ah-cc-soon") {
      await access.loadCerts();
      await access.checkReminders();
      return true;
    }
    const rejected = n === "ah-cc-rej" ? { kind: "client_cert_rejected" as const, code: null, message: "服务器拒绝了证书", server: SERVER, reject_reason: "expired" as const, cert_expired: true } : null;
    void access.requestCert({ server: SERVER, action: "更新 电商结算中心", rejected });
    await sleep(400);
    if (n === "ah-cc-pick" || n === "ah-cc-badpass" || n === "ah-cc-nokey") {
      access.pickCertFile("/Users/linzhiyuan/Documents/证书/lin-zhiyuan.p12");
      await sleep(200);
      if (n !== "ah-cc-pick") {
        access.certDlg.pass = n === "ah-cc-badpass" ? "wrong" : "x";
        await access.submitCert();
        await sleep(400);
      }
    }
    return true;
  }
  if (n.startsWith("ah-ssh-")) {
    if (n === "ah-ssh-set") {
      await toSettings("ssh");
      return true;
    }
    if (n === "ah-ssh-co-https") {
      await checkout("https://svn.yunhe-tech.cn:8443/repos/commerce/settlement/trunk");
      return true;
    }
    await checkout(sshUrl);
    if (n === "ah-ssh-co") return true;
    click(".ah-ssh .btn", "测试连接");
    await sleep(n === "ah-ssh-test" ? 300 : 1300);
    if (/^ah-ssh-(host|changed|nokey|denied|agent)$/.test(n)) {
      click(".ah-ssh .btn", "看原因");
      await sleep(400);
    }
    return true;
  }
  if (n.startsWith("ah-hc-")) {
    if (n === "ah-hc-set") {
      await access.loadCache(path);
      await toSettings("cache");
      return true;
    }
    await toHistory();
    if (n === "ah-hc-run") {
      click(".ah-cchip");
      await sleep(250);
      click(".ah-cp .btn", "开始缓存");
      await sleep(500);
      click(".ah-cchip");
    }
    if (n === "ah-hc-pop") {
      click(".ah-cchip");
      await sleep(300);
    }
    if (n === "ah-hc-off") {
      hs.search = "对账";
      await sleep(1400);
    }
    return true;
  }
  if (n.startsWith("ah-hs-")) {
    const q: Record<string, string> = { "ah-hs-msg": "对账", "ah-hs-author": "陈思琪", "ah-hs-path": "ReconciliationReportExporter", "ah-hs-rev": "4796", "ah-hs-scan": "手续费", "ah-hs-jump": "r4650", "ah-hs-range": "对账", "ah-hs-empty": "不存在的关键词" };
    if (n === "ah-hs-range") hs.days = 30;
    await search(q[n] ?? "对账");
    if (n === "ah-hs-scan") await sleep(900);
    return true;
  }
  if (n.startsWith("ah-is-")) {
    if (n === "ah-is-set" || n.startsWith("ah-is-dlg")) {
      await toSettings("issue");
      if (n.startsWith("ah-is-dlg")) {
        click("#st-issue .st-row .btn", n === "ah-is-dlg" ? "编辑" : "设置");
        await sleep(400);
        if (n === "ah-is-dlg-custom" || n === "ah-is-dlg-err") {
          click(".ah-pre .o", "自定义");
          await sleep(250);
          const set = (id: string, v: string) => {
            const el = document.getElementById(id) as HTMLInputElement | null;
            if (el) {
              el.value = v;
              el.dispatchEvent(new Event("input", { bubbles: true }));
            }
          };
          set("is-regex", n === "ah-is-dlg-err" ? "(SETTLE-\\d+" : "\\b(PT-\\d+)\\b");
          set("is-url", "https://tracker.yunhe-tech.cn/browse/%BUGID%");
          await sleep(900);
        }
      }
      return true;
    }
    if (n === "ah-is-cmt" || n === "ah-is-cmt-none" || n === "ah-is-warn") {
      cs.setDraft(path, n === "ah-is-warn" ? "调整对账任务重试间隔" : "修复跨境对账批次容差，关联 SETTLE-1295 和 SETTLE-1287");
      await router.replace("/commit");
      await waitFor(() => document.querySelector(".cm-ta, .ah-ta"));
      await sleep(600);
      if (n === "ah-is-warn") {
        click(".cm-submit, .btn.pri", "提交");
        await sleep(400);
      }
      return true;
    }
    await toHistory();
    hs.selected = n === "ah-is-two" ? 4819 : 4821;
    await sleep(700);
    if (n === "ah-is-hover") {
      const el = document.querySelector<HTMLElement>(".h2-lg .iss");
      el?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
      el?.dispatchEvent(new MouseEvent("mouseenter", { bubbles: true }));
      await sleep(600);
    }
    return true;
  }
  void wc;
  return true;
}

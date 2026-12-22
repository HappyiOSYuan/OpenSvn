// 客户端证书框的排队：直接调用界面里的 access store，像几个并发的网络命令那样请求证书。
import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

type Entry = { server: string } | null;
type Access = {
  requestCert(o: { server: string; since?: number }): Promise<Entry>;
  cancelCert(): void;
  pickCertFile(f: string): Promise<void>;
  submitCert(): Promise<void>;
  loadCerts(): Promise<void>;
};
type Win = {
  access: Access;
  got: Record<string, string>;
  ask(key: string, server: string, since?: number): void;
  opensvn: { invoke(m: string, p: Record<string, unknown>): Promise<unknown> };
};

const A = "https://a.example.com:443";
const B = "https://b.example.com:443";

async function setup(page: Page) {
  await page.evaluate(async () => {
    type Root = { __vue_app__: { config: { globalProperties: { $pinia: { _s: Map<string, unknown> } } } } };
    const w = window as unknown as Win;
    w.access = (document.querySelector("#app") as unknown as Root).__vue_app__.config.globalProperties.$pinia._s.get("access") as Access;
    await w.access.loadCerts();
    w.got = {};
    w.ask = (key, server, since) => void w.access.requestCert({ server, since }).then((e) => (w.got[key] = e?.server ?? "取消"));
  });
}
const ask = (page: Page, key: string, server: string, since?: number) => page.evaluate(([k, s, n]) => (window as unknown as Win).ask(k as string, s as string, n as number | undefined), [key, server, since] as const);
const got = (page: Page) => page.evaluate(() => (window as unknown as Win).got);
const save = (page: Page) =>
  page.evaluate(async () => {
    const { access } = window as unknown as Win;
    await access.pickCertFile("/Users/linzhiyuan/linzhiyuan.p12");
    await access.submitCert();
  });
const dialog = (page: Page) => page.getByRole("dialog", { name: "这台服务器要求客户端证书" });

test("UI-128 证书请求排队：后来的不取消先来的，同一服务器合并，取消只影响当前服务器", async ({ openScenario }) => {
  const page = await openScenario("ah-idle");
  await setup(page);
  await ask(page, "a1", A);
  await ask(page, "b1", B);
  await ask(page, "a2", A);
  await ask(page, "b2", B);
  await expect(dialog(page)).toContainText(A);
  expect(await got(page)).toEqual({});
  await dialog(page).getByRole("button", { name: "取消" }).click();
  await expect(dialog(page)).toContainText(B);
  expect(await got(page)).toEqual({ a1: "取消", a2: "取消" });
  await save(page);
  await expect.poll(() => got(page)).toEqual({ a1: "取消", a2: "取消", b1: B, b2: B });
  await expect(dialog(page)).toHaveCount(0);
});

test("UI-129 证书请求：轮到时服务器已配好证书就不弹窗；刚被拒的证书仍然要问", async ({ openScenario }) => {
  const page = await openScenario("ah-idle");
  await setup(page);
  await ask(page, "a", A);
  await ask(page, "b", B);
  await expect(dialog(page)).toContainText(A);
  // b 排队期间，它的服务器配好了证书。
  await page.evaluate(async (server) => {
    const w = window as unknown as Win;
    const real = w.opensvn.invoke;
    const entry = { server, file: "/Users/linzhiyuan/b.p12", subject: "林致远" };
    w.opensvn.invoke = async (m, p) => (m === "client_cert_list" ? { ok: [entry] } : real(m, p));
    await w.access.loadCerts();
  }, B);
  await dialog(page).getByRole("button", { name: "取消" }).click();
  await expect.poll(() => got(page)).toEqual({ a: "取消", b: B });
  await expect(dialog(page)).toHaveCount(0);
  // 证书保存之前发出、之后才失败的请求：直接用它。
  await ask(page, "late", B, 0);
  await expect.poll(async () => (await got(page)).late).toBe(B);
  await expect(dialog(page)).toHaveCount(0);
  // 保存之后发出的请求还被拒：这张证书不行，要问。
  await ask(page, "again", B);
  await expect(dialog(page)).toContainText(B);
  expect((await got(page)).again).toBeUndefined();
});

// Screenshot mode (?visual=1, set by scripts/visual-runner.mjs): freeze the page's clock so that
// "5 秒前" labels, running-command timers and the like draw the same pixels on every run.
// Imported first by src/mock/index.ts (so it runs before the other mock modules read the time) and only
// active with the parameter: `npm run dev:mock` keeps the real clock. Never part of the production bundle.
// The frozen moment is NOW0 of src/mock/exData.ts (the design's "now", 12-19 15:44, local time).
const FROZEN = new Date(2026, 11, 19, 15, 44, 0).getTime();

if (new URLSearchParams(window.location.search).get("visual") === "1") {
  const Real = Date;
  class FrozenDate extends Real {
    constructor(...args: unknown[]) {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      super(...((args.length ? args : [FROZEN]) as [any]));
    }
    static now() {
      return FROZEN;
    }
  }
  globalThis.Date = FrozenDate as unknown as DateConstructor;
}

export {};

import { reactive } from "vue";

/** The one tooltip of an issue link: shown 350ms after the pointer stops on it. */
export const issueTip = reactive({ open: false, x: 0, y: 0, ax: 20, text: "", url: "" });
let timer = 0;

export function showIssueTip(el: HTMLElement, text: string, url: string) {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => {
    const r = el.getBoundingClientRect();
    const width = 340;
    const x = Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    issueTip.x = x;
    issueTip.y = r.bottom + 8;
    issueTip.ax = Math.max(12, Math.min(r.left + r.width / 2 - x, width - 12));
    issueTip.text = text;
    issueTip.url = url;
    issueTip.open = true;
  }, 350);
}
export function hideIssueTip() {
  window.clearTimeout(timer);
  issueTip.open = false;
}

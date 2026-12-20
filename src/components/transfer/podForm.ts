import { isActive, type XfSession } from "../../stores/transfer";

/** Which form of the status pod a transfer session takes (handoff 3.2); width and height follow it. */
export type PodForm = "confirm" | "inline" | "prep" | "run" | "write" | "checkout" | "cancelled" | "stopped" | "fail";

/** `onCommitPage`: the commit page itself shows list and card, so the pod shrinks to one line there. */
export function podForm(s: XfSession, panelOpen: boolean, onCommitPage = false): PodForm {
  if (s.op === "checkout") return "checkout";
  if (s.phase === "cancelled") return "cancelled";
  if (s.phase === "stopped") return "stopped";
  if (s.phase === "fail") return "fail";
  if (!isActive(s)) return "fail";
  if (s.op === "commit" && onCommitPage && !panelOpen) return "inline";
  if (s.confirm && !panelOpen) return "confirm";
  if (s.phase === "prep" || s.phase === "scan") return "prep";
  if (s.phase === "write") return "write";
  return "run";
}

export function podWidth(form: PodForm, s: XfSession, sized: boolean): number {
  const cm = s.op === "commit";
  switch (form) {
    case "confirm":
      return 556;
    case "inline":
      return 396;
    case "prep":
      return cm ? 452 : 470;
    case "write":
      return 476;
    case "run":
      return sized ? 596 : 470;
    case "checkout":
      return 470;
    case "cancelled":
      return 452;
    default:
      return 486;
  }
}

/** The one-row forms are 44px high, the others 52px. */
export const podTall = (form: PodForm) => !["inline", "cancelled", "stopped", "fail", "confirm"].includes(form);

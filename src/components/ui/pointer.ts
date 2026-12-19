/** Where the last click or key press happened: dialogs and menus slide in from that direction (handoff 5). */
export const lastPointer = { x: -1, y: -1 };

if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    (e) => {
      lastPointer.x = e.clientX;
      lastPointer.y = e.clientY;
    },
    true,
  );
}

/** CSS custom properties `--dx` / `--dy`: 30% of the offset from the window center to the trigger point. */
export function originOffset(): Record<string, string> {
  if (lastPointer.x < 0) return { "--dx": "0px", "--dy": "12px" };
  const dx = (lastPointer.x - window.innerWidth / 2) * 0.3;
  const dy = (lastPointer.y - window.innerHeight / 2) * 0.3;
  return { "--dx": `${dx.toFixed(0)}px`, "--dy": `${dy.toFixed(0)}px` };
}

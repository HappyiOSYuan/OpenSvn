// What the user was doing when the page refused to close (unsaved work), and when a downloaded
// update may be installed. No electron imports and only erasable TypeScript: tested with plain node.

export type CloseStep = "quit" | "close" | "reload";

export class CloseIntent {
  private quit = false;
  private window = false;

  /** `before-quit`: Cmd+Q, the menu, "restart to update". */
  quitRequested(): void {
    this.quit = true;
  }

  /** The window's `close` event (it comes before the page can refuse). */
  windowClosing(): void {
    this.window = true;
  }

  /** Whether what is closing right now ends the app (on macOS closing the window alone does not). */
  exits(platform: string): boolean {
    return this.quit || (this.window && platform !== "darwin");
  }

  windowClosed(): void {
    this.window = false;
  }

  /**
   * The user answered the page's "unsaved changes" question. `proceed`: saved or discarded.
   * Returns what to carry on with, or null when the user stays (the pending quit is forgotten).
   */
  answer(proceed: boolean): CloseStep | null {
    const step: CloseStep | null = !proceed ? null : this.quit ? "quit" : this.window ? "close" : "reload";
    this.window = false;
    if (!proceed) this.quit = false;
    return step;
  }
}

/**
 * Asked at `will-quit`, when every window has closed and nothing can stop the quit any more; the
 * install must not be started before that. "relaunch": the user pressed "restart to update".
 */
export function installAtQuit(s: { requested: boolean; started: boolean; ready: boolean; onQuit: boolean; busy: boolean }): "relaunch" | "quiet" | null {
  if (s.started || !s.ready) return null;
  if (s.requested) return "relaunch";
  return s.onQuit && !s.busy ? "quiet" : null;
}

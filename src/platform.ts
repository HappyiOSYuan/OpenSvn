import { ref } from "vue";
import { appInfo } from "./api/svn";

/** "macos" | "windows" | "linux" once app_info has answered; empty before that. */
export const platformName = ref("");

/**
 * Read the platform facts once at start. Without a system material (Linux, Windows before 11)
 * `html.no-vibrancy` turns the translucent sidebar and the transparent window into solid colors.
 */
export async function applyPlatform(): Promise<void> {
  try {
    const info = await appInfo();
    document.documentElement.classList.toggle("no-vibrancy", !info.vibrancy);
    document.documentElement.dataset.platform = info.platform;
    platformName.value = info.platform;
  } catch {
    /* backend without app_info: keep the default (translucent) look */
  }
}

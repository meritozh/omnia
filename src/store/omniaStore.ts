import { signal } from "nsh";
import { promptForUpdate, shellInfo } from "nsh/updater";
import {
  Magpie,
  Omnia,
  Permissions,
  type MagpieModelInfo,
  type MagpieStatus,
  type OmniaConfig,
  type PermissionStatus,
  type RuntimeSnapshot,
} from "omnia-native";

export type ScreenId = "main" | "settings";

export const screen = signal<ScreenId>("main");
export const config = signal<OmniaConfig>(Omnia.config());
export const snapshot = signal<RuntimeSnapshot>(Omnia.status());
export const magpie = signal<MagpieStatus>(Magpie.cachedStatus());
export const perms = signal<PermissionStatus>(Permissions.status());
export const refreshingMagpie = signal(false);
export const checkingUpdate = signal(false);
export const notice = signal("");

export const sandboxInput = signal("zhe ban poster zai Figma li tiao hao le, PDF fa ni WeChat le.");
export const sandboxOutput = signal("");
export const sandboxBusy = signal(false);
export const sandboxError = signal("");

let initialized = false;
let noticeTimer: ReturnType<typeof setTimeout> | null = null;
let pollTimer: ReturnType<typeof setTimeout> | null = null;

export function showNotice(msg: string) {
  notice.set(msg);
  if (noticeTimer) clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => {
    notice.set("");
  }, 1800);
}

export function initStore() {
  if (initialized) return;
  initialized = true;

  // Defer initial async probe & polling out of the render/effect stack so no
  // signal is written synchronously inside an effect.
  setTimeout(() => {
    perms.set(Permissions.status());
    refreshMagpie();
    schedulePoll();
    // Quiet background check on packaged desktop builds; no-op in dev/test runs.
    void checkForUpdates(true);
  }, 0);
}

export function appVersionLabel(): string {
  try {
    const info = shellInfo();
    if (info.version) {
      return info.build ? `v${info.version} (${info.build})` : `v${info.version}`;
    }
  } catch {
    // Dev/test host without packaged shell metadata.
  }
  return "v0.1.0";
}

export async function checkForUpdates(quiet = false): Promise<void> {
  if (!quiet && checkingUpdate()) return;
  if (!quiet) checkingUpdate.set(true);
  try {
    await promptForUpdate({ quiet, locale: "zh-CN" });
  } catch {
    if (!quiet) showNotice("检查更新失败，请稍后重试");
  } finally {
    if (!quiet) checkingUpdate.set(false);
  }
}

function schedulePoll() {
  if (pollTimer) clearTimeout(pollTimer);
  const st = Omnia.status();
  snapshot.set(st);

  // Fast 90ms polling during active recording/arming/processing so HUD waveform
  // feels snappy; gentle 350ms polling when idle.
  const active =
    st.phase === "arming" ||
    st.phase === "recording" ||
    st.phase === "transcribing" ||
    st.phase === "converting" ||
    st.hudVisible;
  const interval = active ? 90 : 350;

  pollTimer = setTimeout(() => {
    schedulePoll();
  }, interval);
}

export function refreshPermissions() {
  perms.set(Permissions.status());
  snapshot.set(Omnia.status());
}

export function requestAccessibility() {
  Permissions.requestAccessibility();
  setTimeout(refreshPermissions, 500);
}

export function requestMicrophone() {
  perms.set(Permissions.requestMicrophone());
  setTimeout(refreshPermissions, 600);
}

export function openAccessibilitySettings() {
  try {
    Permissions.openAccessibilitySettings();
  } catch (e) {
    showNotice(String(e));
  }
}

export function openMicrophoneSettings() {
  try {
    Permissions.openMicrophoneSettings();
  } catch (e) {
    showNotice(String(e));
  }
}

export function refreshMagpie() {
  refreshingMagpie.set(true);
  try {
    const status = Magpie.refresh();
    magpie.set(status);
    // Sync any auto-picked default models back into UI config state.
    config.set(Omnia.config());
  } finally {
    refreshingMagpie.set(false);
  }
}

export function openMagpieApp() {
  try {
    Magpie.openApp();
  } catch (e) {
    showNotice(String(e));
  }
}

export function updateConfig(patch: Partial<OmniaConfig>) {
  const next: OmniaConfig = { ...config(), ...patch };
  try {
    const saved = Omnia.saveConfig(next);
    config.set(saved);
    snapshot.set(Omnia.status());
  } catch (e) {
    showNotice(`保存失败: ${String(e)}`);
  }
}

export function runSandboxConvert() {
  const text = sandboxInput().trim();
  if (!text || sandboxBusy()) return;
  sandboxBusy.set(true);
  sandboxError.set("");
  try {
    const out = Omnia.convertPinyin(text);
    sandboxOutput.set(out);
    snapshot.set(Omnia.status());
  } catch (e) {
    sandboxError.set(String(e));
  } finally {
    sandboxBusy.set(false);
  }
}

export function copyText(text: string) {
  try {
    Omnia.copyText(text);
    showNotice("已复制到剪贴板");
  } catch (e) {
    showNotice(`复制失败: ${String(e)}`);
  }
}

export function clearHistory() {
  Omnia.clearHistory();
  snapshot.set(Omnia.status());
}

export function sortedVoiceModels(): MagpieModelInfo[] {
  const list = [...magpie().models];
  list.sort((a, b) => {
    const score = (m: MagpieModelInfo) =>
      (m.supportsAudioTranscription ? 2 : 0) + (m.supportsAudioChat ? 1 : 0);
    return score(b) - score(a);
  });
  return list;
}

export function sortedPinyinModels(): MagpieModelInfo[] {
  const list = [...magpie().models];
  list.sort((a, b) => {
    const isFast = (id: string) =>
      /haiku|highspeed|flash|mini|nano|fast|lite|turbo|4b|7b|8b/i.test(id) ? 1 : 0;
    const scoreA = (a.supportsTextChat ? 2 : 0) + isFast(a.id);
    const scoreB = (b.supportsTextChat ? 2 : 0) + isFast(b.id);
    return scoreB - scoreA;
  });
  return list;
}

export function triggerKeyLabel(key: string): string {
  switch (key) {
    case "left_option":
      return "Left ⌥";
    case "right_command":
      return "Right ⌘";
    default:
      return "Right ⌥";
  }
}

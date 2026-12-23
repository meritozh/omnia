import { openUrl, signal } from "nsh";
import { Application } from "nsh/desktop";
import {
  checkForUpdate,
  downloadUpdate,
  installAndRestart,
  installOnQuit,
  promptForUpdate,
  shellInfo,
  type AppUpdate,
} from "nsh/updater";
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
export const launchAtLogin = signal(false);

export const checkingUpdate = signal(false);
export const availableUpdate = signal<AppUpdate | null>(null);
export const downloadingUpdate = signal(false);
export const updateDownloadPct = signal(0);
export const updateInstallQueued = signal(false);
export const notice = signal("");

export const sandboxInput = signal("zhe ban poster zai Figma li tiao hao le, PDF fa ni WeChat le.");
export const sandboxOutput = signal("");
export const sandboxBusy = signal(false);
export const sandboxError = signal("");

let initialized = false;
let noticeTimer: ReturnType<typeof setTimeout> | null = null;
let pollTimer: ReturnType<typeof setTimeout> | null = null;
let updateAbort: AbortController | null = null;

export function showNotice(msg: string) {
  notice.set(msg);
  if (noticeTimer) clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => {
    notice.set("");
  }, 2400);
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
    void Application.launchAtLogin()
      .then((enabled) => launchAtLogin.set(enabled))
      .catch(() => {});
    // Quiet background check on packaged desktop builds; no-op in dev/test runs.
    void checkForUpdates(true);
  }, 0);
}

export async function toggleLaunchAtLogin(enabled: boolean): Promise<void> {
  try {
    await Application.setLaunchAtLogin(enabled);
    launchAtLogin.set(await Application.launchAtLogin());
  } catch (err) {
    showNotice(`设置登录自启失败: ${String(err)}`);
  }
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

export async function checkForUpdates(quiet = false): Promise<AppUpdate | null> {
  if (checkingUpdate()) return availableUpdate();
  checkingUpdate.set(true);
  try {
    const found = await checkForUpdate({ locale: "zh-CN" });
    availableUpdate.set(found);
    if (!found) {
      updateInstallQueued.set(false);
      if (!quiet) showNotice("Omnia 已是最新版本");
    } else if (!quiet) {
      showNotice(`发现新版本 v${found.version}`);
    }
    return found;
  } catch (err) {
    if (!quiet) {
      showNotice(`检查更新失败: ${String(err)}`);
    }
    return null;
  } finally {
    checkingUpdate.set(false);
  }
}

export async function promptAppUpdate(quiet = false): Promise<void> {
  try {
    await promptForUpdate({ quiet, locale: "zh-CN" });
  } catch (err) {
    if (!quiet) {
      showNotice(`检查更新失败: ${String(err)}`);
    }
  }
}

export async function downloadAndInstallUpdate(onQuitOnly = false): Promise<void> {
  if (downloadingUpdate()) return;
  const upd = availableUpdate();
  if (!upd) return;
  if (!upd.canInstall) {
    await openUpdateDownloadUrl();
    return;
  }
  if (!onQuitOnly && updateInstallQueued()) {
    try {
      await installAndRestart();
    } catch (err) {
      updateInstallQueued.set(false);
      showNotice(`安装更新失败: ${String(err)}`);
    }
    return;
  }

  const controller = new AbortController();
  updateAbort = controller;
  downloadingUpdate.set(true);
  updateDownloadPct.set(0);
  try {
    await downloadUpdate(
      ({ received, total }) => {
        if (total && total > 0) {
          updateDownloadPct.set(Math.min(100, Math.round((received * 100) / total)));
        }
      },
      { signal: controller.signal },
    );
    updateDownloadPct.set(100);
    if (onQuitOnly) {
      await installOnQuit();
      updateInstallQueued.set(true);
      showNotice("更新已下载，将在退出 Omnia 时自动安装");
    } else {
      await installAndRestart();
    }
  } catch (err) {
    const isAbort =
      (err instanceof Error && err.name === "AbortError") ||
      String(err).includes("ABORT_ERR");
    if (!isAbort) {
      showNotice(`下载更新失败: ${String(err)}`);
    }
  } finally {
    if (updateAbort === controller) updateAbort = null;
    downloadingUpdate.set(false);
  }
}

export function cancelUpdateDownload() {
  updateAbort?.abort();
}

export async function openUpdateDownloadUrl(): Promise<void> {
  const upd = availableUpdate();
  if (!upd?.url) return;
  try {
    await openUrl(upd.url);
  } catch (err) {
    showNotice(`打开下载链接失败: ${String(err)}`);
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

import {
  type Bounds,
  type Point,
  type Size,
  View,
  cleanup,
  colorScheme,
  effect,
  mount,
} from "nsh";
import { Application, Tray, Window, currentWindow, displays } from "nsh/desktop";
import trayIcon from "./assets/tray.svg";
import { HudOverlay } from "./src/components/HudOverlay";
import { MainView } from "./src/components/MainView";
import { SettingsView } from "./src/components/SettingsView";
import {
  checkForUpdates,
  config,
  initStore,
  openMagpieApp,
  refreshMagpie,
  refreshPermissions,
  screen,
  snapshot,
  updateConfig,
} from "./src/store/omniaStore";

const PANEL_SIZE: Size = { width: 400, height: 640 };
const HUD_SIZE: Size = { width: 360, height: 76 };

function anchorBelowIcon(iconBounds: Bounds, size: Size): Point {
  const all = displays();
  const display =
    all.find(
      (d) =>
        iconBounds.origin.x >= d.bounds.origin.x &&
        iconBounds.origin.x < d.bounds.origin.x + d.bounds.size.width,
    ) ?? all[0];

  const rawX = Math.round(iconBounds.origin.x + iconBounds.size.width / 2 - size.width / 2);
  const rawY = Math.round(iconBounds.origin.y + iconBounds.size.height + 6);
  if (!display) return { x: rawX, y: rawY };

  const vis = display.visibleBounds;
  const minX = vis.origin.x + 8;
  const maxX = vis.origin.x + vis.size.width - size.width - 8;
  const maxY = vis.origin.y + vis.size.height - size.height - 8;
  return {
    x: Math.max(minX, Math.min(rawX, maxX)),
    y: Math.max(vis.origin.y + 4, Math.min(rawY, maxY)),
  };
}

function bottomCenterHudPosition(): Point {
  const all = displays();
  const primary = all.find((d) => d.primary) ?? all[0];
  if (!primary) {
    return { x: 520, y: 760 };
  }
  const vis = primary.visibleBounds;
  const x = Math.round(vis.origin.x + (vis.size.width - HUD_SIZE.width) / 2);
  const y = Math.round(vis.origin.y + vis.size.height - HUD_SIZE.height - 28);
  return { x, y };
}

function AppShell() {
  initStore();
  const win = currentWindow();
  let lastHideAt = 0;

  win.on("closePress", () => {
    lastHideAt = Date.now();
    win.hide();
  });

  const toggleFromTray = (bounds: Bounds | null) => {
    const st = win.state();
    const visible = Boolean(st?.visible);
    if (visible) {
      lastHideAt = Date.now();
      win.hide();
      return;
    }
    if (Date.now() - lastHideAt < 250) return;
    refreshPermissions();
    if (bounds) {
      win.setBounds({ origin: anchorBelowIcon(bounds, PANEL_SIZE) });
    }
    win.show();
    win.focus();
  };

  effect(() => {
    colorScheme();
    const cfg = config();
    const st = snapshot();

    const titleRuns =
      st.phase === "recording"
        ? [{ text: "REC" }]
        : st.phase === "transcribing" || st.phase === "converting"
          ? [{ text: "…" }]
          : [];

    const tooltip = !cfg.enabled
      ? "Omnia — 已暂停"
      : st.phase === "recording"
        ? "Omnia — 正在录音"
        : st.listening
          ? "Omnia — 监听中（短按右⌥转拼音 / 长按≥1s语音）"
          : "Omnia — 需要辅助功能权限";

    Tray.set({
      icon: trayIcon,
      tooltip,
      title: titleRuns,
      titlePlacement: "right",
      onClick: ({ bounds }) => toggleFromTray(bounds),
      menu: [
        {
          label: win.state()?.visible ? "隐藏 Omnia" : "显示 Omnia",
          onSelect: () => toggleFromTray(null),
        },
        {
          label: cfg.enabled ? "暂停快捷键监听" : "启用快捷键监听",
          onSelect: () => updateConfig({ enabled: !cfg.enabled }),
        },
        { type: "separator" },
        {
          label: "刷新 Magpie 模型",
          onSelect: () => refreshMagpie(),
        },
        {
          label: "打开 Magpie",
          onSelect: () => openMagpieApp(),
        },
        {
          label: "检查更新…",
          onSelect: () => void checkForUpdates(false),
        },
        { type: "separator" },
        {
          label: "退出 Omnia",
          onSelect: () => Application.quit(),
        },
      ],
    });
  });

  cleanup(() => Tray.set(null));

  return (
    <View style={{ flex: 1 }}>
      <If when={screen() === "main"}>
        <MainView />
      </If>
      <If when={screen() === "settings"}>
        <SettingsView />
      </If>
    </View>
  );
}

mount(() => (
  <>
    <Window
      id="main"
      title="Omnia"
      defaultSize={PANEL_SIZE}
      resizable={false}
      maximizable={false}
      closeOnPress={false}
      level="floating"
    >
      {AppShell}
    </Window>
    <Window
      id="hud"
      title="Omnia HUD"
      kind="overlay"
      frame="none"
      focusable={false}
      activate={false}
      transparent={true}
      shadow={false}
      level="floating"
      workspaces="all"
      pointerEvents="none"
      open={snapshot().hudVisible}
      defaultSize={HUD_SIZE}
      defaultPosition={bottomCenterHudPosition()}
    >
      {HudOverlay}
    </Window>
  </>
));

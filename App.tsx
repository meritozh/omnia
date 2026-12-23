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
  availableUpdate,
  config,
  initStore,
  launchAtLogin,
  openMagpieApp,
  promptAppUpdate,
  refreshMagpie,
  refreshPermissions,
  screen,
  snapshot,
  toggleLaunchAtLogin,
  updateConfig,
} from "./src/store/omniaStore";

const PANEL_SIZE: Size = { width: 400, height: 640 };
const HUD_SIZE: Size = { width: 360, height: 76 };

function anchorTopRight(size: Size): Point {
  const all = displays();
  const display = all.find((d) => d.primary) ?? all[0];
  if (!display) return { x: 12, y: 32 };
  const vis = display.visibleBounds;
  return {
    x: Math.max(vis.origin.x + 8, Math.round(vis.origin.x + vis.size.width - size.width - 12)),
    y: Math.round(vis.origin.y + 6),
  };
}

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
  let lastTrayBounds: Bounds | null = null;
  let lastHideAt = 0;

  win.setBounds({ origin: anchorTopRight(PANEL_SIZE), size: PANEL_SIZE });

  const hidePanel = () => {
    lastHideAt = Date.now();
    win.hide();
  };

  const showPanelAt = (bounds: Bounds | null) => {
    if (bounds) lastTrayBounds = bounds;
    refreshPermissions();
    const target = lastTrayBounds
      ? anchorBelowIcon(lastTrayBounds, PANEL_SIZE)
      : anchorTopRight(PANEL_SIZE);
    win.setBounds({ origin: target, size: PANEL_SIZE });
    win.show();
    win.focus();
  };

  // True macOS menu-bar popover behavior: hide on close press or clicking outside.
  win.on("closePress", hidePanel);
  win.on("focusChange", ({ focused }) => {
    if (!focused) hidePanel();
  });
  Application.on("reopen", () => showPanelAt(lastTrayBounds));

  const toggleFromTray = (bounds: Bounds | null) => {
    if (bounds) lastTrayBounds = bounds;
    const st = win.state();
    const visible = Boolean(st?.visible);
    if (visible) {
      hidePanel();
      return;
    }
    if (Date.now() - lastHideAt < 250) return;
    showPanelAt(bounds);
  };

  effect(() => {
    colorScheme();
    const cfg = config();
    const st = snapshot();
    const visible = Boolean(win.state()?.visible);
    const pendingUpdate = availableUpdate();
    const autoLaunch = launchAtLogin();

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
          label: visible ? "隐藏 Omnia" : "显示 Omnia",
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
        { type: "separator" },
        {
          label: pendingUpdate
            ? `发现更新 v${pendingUpdate.version}…`
            : "检查更新…",
          onSelect: () => void promptAppUpdate(false),
        },
        {
          label: "登录时自动启动",
          checked: autoLaunch,
          onSelect: () => void toggleLaunchAtLogin(!autoLaunch),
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
    <View
      class="flex-1 overflow-hidden rounded-xl border border-border bg-background"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          if (screen() === "settings") {
            screen.set("main");
          } else {
            hidePanel();
          }
        }
      }}
    >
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
      kind="popup"
      frame="none"
      transparent={true}
      defaultSize={PANEL_SIZE}
      resizable={false}
      movable={false}
      minimizable={false}
      maximizable={false}
      closable={false}
      closeOnPress={false}
      closeOnEscape={false}
      closeOnBlur={false}
      level="floating"
      taskbar={false}
      workspaces="all"
      shadow={true}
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

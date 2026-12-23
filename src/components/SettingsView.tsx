import { Scroll, Text, View } from "nsh";
import { Button, Input, Progress, Select, Switch } from "nsh/base";
import {
  appVersionLabel,
  availableUpdate,
  cancelUpdateDownload,
  checkForUpdates,
  checkingUpdate,
  config,
  downloadAndInstallUpdate,
  downloadingUpdate,
  launchAtLogin,
  notice,
  openAccessibilitySettings,
  openMicrophoneSettings,
  openUpdateDownloadUrl,
  refreshMagpie,
  screen,
  showNotice,
  toggleLaunchAtLogin,
  updateConfig,
  updateDownloadPct,
  updateInstallQueued,
} from "../store/omniaStore";

function Section(props: { title: string; children: any }) {
  return (
    <View class="gap-2.5 rounded-(--radius-card) border border-border bg-card p-3">
      <Text class="text-[12px] font-semibold text-foreground">{props.title}</Text>
      {props.children}
    </View>
  );
}

export function SettingsView() {
  const cfg = () => config();
  const upd = () => availableUpdate();

  const holdOptions = [
    { value: "600", title: "0.6 秒" },
    { value: "800", title: "0.8 秒" },
    { value: "1000", title: "1.0 秒（默认）" },
    { value: "1200", title: "1.2 秒" },
    { value: "1500", title: "1.5 秒" },
  ];

  return (
    <View class="flex-1 bg-background">
      {/* Header */}
      <View class="flex-row items-center justify-between border-b border-border bg-card px-3.5 py-3">
        <Button
          testID="back-main"
          onPress={() => screen.set("main")}
          class="h-7 rounded-(--radius-control) bg-secondary px-2.5 hover:bg-accent"
        >
          <Text class="text-[11.5px] font-medium text-foreground">← 返回</Text>
        </Button>
        <Text class="text-[13.5px] font-semibold text-foreground">Omnia 设置</Text>
        <View class="w-12" />
      </View>

      <Scroll class="flex-1" contentStyle={{ padding: 12, gap: 10 }}>
        {/* Toast Notice */}
        <If when={notice().length > 0}>
          <View testID="settings-notice" class="rounded-(--radius-control) bg-info-soft px-3 py-1.5">
            <Text class="text-[11.5px] font-medium text-info">{notice()}</Text>
          </View>
        </If>

        {/* Shortcut Settings */}
        <Section title="快捷键与触发判定">
          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">双模触发键（短按转拼音 · 长按语音）</Text>
            <Select
              items={[
                { value: "right_option", title: "Right Option (右 ⌥，推荐)" },
                { value: "left_option", title: "Left Option (左 ⌥)" },
                { value: "right_command", title: "Right Command (右 ⌘)" },
              ]}
              value={cfg().triggerKey}
              accessibilityLabel="触发键"
              onChange={({ value }) => {
                if (value !== null) updateConfig({ triggerKey: value });
              }}
              popupClass="rounded-(--radius-card) border border-border bg-popover p-1"
              listClass="gap-0.5"
              itemClass="rounded-md px-2.5 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary"
              trigger={
                <View class="h-8 flex-row items-center justify-between rounded-(--radius-control) border border-border bg-background px-2.5">
                  <Text class="text-[11.5px] text-foreground">
                    {cfg().triggerKey === "left_option"
                      ? "Left Option (左 ⌥)"
                      : cfg().triggerKey === "right_command"
                        ? "Right Command (右 ⌘)"
                        : "Right Option (右 ⌥，推荐)"}
                  </Text>
                  <Text class="text-[10px] text-muted-foreground">▾</Text>
                </View>
              }
            />
          </View>

          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">长按进入语音识别阈值</Text>
            <Select
              items={holdOptions}
              value={String(cfg().holdThresholdMs)}
              accessibilityLabel="长按阈值"
              onChange={({ value }) => {
                if (value !== null) {
                  const ms = Number.parseInt(value, 10);
                  if (!Number.isNaN(ms)) updateConfig({ holdThresholdMs: ms });
                }
              }}
              popupClass="rounded-(--radius-card) border border-border bg-popover p-1"
              listClass="gap-0.5"
              itemClass="rounded-md px-2.5 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary"
              trigger={
                <View class="h-8 flex-row items-center justify-between rounded-(--radius-control) border border-border bg-background px-2.5">
                  <Text class="text-[11.5px] text-foreground">
                    {holdOptions.find((o) => o.value === String(cfg().holdThresholdMs))?.title ??
                      `${cfg().holdThresholdMs} ms`}
                  </Text>
                  <Text class="text-[10px] text-muted-foreground">▾</Text>
                </View>
              }
            />
          </View>
        </Section>

        {/* Magpie Overrides */}
        <Section title="Magpie 网关连接">
          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">
              自定义 Gateway URL（留空则自动读取本机 Magpie）
            </Text>
            <Input
              value={cfg().magpieGatewayUrl}
              placeholder="http://127.0.0.1:3425"
              accessibilityLabel="Magpie Gateway URL"
              onChange={({ value }) => updateConfig({ magpieGatewayUrl: value })}
              class="h-8 rounded-(--radius-control) border border-border bg-background px-2.5 text-[11.5px] font-mono text-foreground"
            />
          </View>

          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">
              Gateway API Key（本机默认留空；远程或受限密钥时填写）
            </Text>
            <Input
              value={cfg().magpieApiKey}
              masked={true}
              placeholder="可选"
              accessibilityLabel="Magpie API Key"
              onChange={({ value }) => updateConfig({ magpieApiKey: value })}
              class="h-8 rounded-(--radius-control) border border-border bg-background px-2.5 text-[11.5px] font-mono text-foreground"
            />
          </View>

          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">
              手动指定语音模型 Slug（若某 ASR 模型不在 /v1/models 列表中）
            </Text>
            <Input
              value={cfg().voiceModel}
              placeholder="如 openai/whisper-1 或 tensamo/qwen3-asr"
              accessibilityLabel="手动指定语音模型"
              onChange={({ value }) => updateConfig({ voiceModel: value })}
              class="h-8 rounded-(--radius-control) border border-border bg-background px-2.5 text-[11.5px] font-mono text-foreground"
            />
          </View>

          <Button
            onPress={() => {
              refreshMagpie();
              showNotice("已重新探测 Magpie 网关");
            }}
            class="h-8 items-center justify-center rounded-(--radius-control) bg-secondary hover:bg-accent"
          >
            <Text class="text-[11.5px] font-medium text-foreground">重新连接并同步模型列表</Text>
          </Button>
        </Section>

        {/* Vocabulary & UX */}
        <Section title="词表与体验">
          <View class="gap-1">
            <Text class="text-[11px] text-muted-foreground">
              常用专有名词提示（逗号分隔，同时优化语音识别与拼音保留）
            </Text>
            <Input
              value={cfg().customVocabulary}
              placeholder="Omnia, Magpie, nsh.dev, Figma, WeChat"
              accessibilityLabel="常用专有名词"
              onChange={({ value }) => updateConfig({ customVocabulary: value })}
              class="h-8 rounded-(--radius-control) border border-border bg-background px-2.5 text-[11.5px] text-foreground"
            />
          </View>

          <View class="flex-row items-center justify-between pt-1">
            <View class="flex-1 gap-0.5 pr-3">
              <Text class="text-[12px] font-medium text-foreground">登录时自动启动</Text>
              <Text class="text-[10.5px] text-muted-foreground">
                系统登录后常驻菜单栏，不占用程序坞图标
              </Text>
            </View>
            <Switch
              testID="launch-at-login-switch"
              checked={launchAtLogin()}
              accessibilityLabel="登录时自动启动"
              onChange={({ checked }) => void toggleLaunchAtLogin(checked)}
              trackClass="h-5 w-9 rounded-full bg-input p-0.5 checked:bg-primary"
              thumbClass="size-4 rounded-full bg-card"
            />
          </View>

          <View class="flex-row items-center justify-between pt-1">
            <View class="flex-1 gap-0.5 pr-3">
              <Text class="text-[12px] font-medium text-foreground">显示悬浮状态条（HUD）</Text>
              <Text class="text-[10.5px] text-muted-foreground">
                在屏幕底部显示无焦点状态提示与录音波形
              </Text>
            </View>
            <Switch
              checked={cfg().showHud}
              accessibilityLabel="显示悬浮状态条"
              onChange={({ checked }) => updateConfig({ showHud: checked })}
              trackClass="h-5 w-9 rounded-full bg-input p-0.5 checked:bg-primary"
              thumbClass="size-4 rounded-full bg-card"
            />
          </View>

          <View class="flex-row items-center justify-between pt-1">
            <View class="flex-1 gap-0.5 pr-3">
              <Text class="text-[12px] font-medium text-foreground">注入后自动恢复剪贴板</Text>
              <Text class="text-[10.5px] text-muted-foreground">
                使用 Cmd+V 注入文本后自动还原原剪贴板内容
              </Text>
            </View>
            <Switch
              checked={cfg().restoreClipboard}
              accessibilityLabel="注入后自动恢复剪贴板"
              onChange={({ checked }) => updateConfig({ restoreClipboard: checked })}
              trackClass="h-5 w-9 rounded-full bg-input p-0.5 checked:bg-primary"
              thumbClass="size-4 rounded-full bg-card"
            />
          </View>
        </Section>

        {/* Software Updates (nsh/updater) */}
        <Section title="软件更新">
          <View class="flex-row items-center justify-between gap-2">
            <View class="flex-1 gap-0.5">
              <View class="flex-row items-center gap-1.5">
                <Text class="text-[12px] font-medium text-foreground">
                  Omnia {appVersionLabel()}
                </Text>
                <If when={upd()}>
                  <View class="rounded-full bg-info-soft px-2 py-0.5">
                    <Text class="text-[10px] font-semibold text-info">
                      新版本 v{upd()?.version}
                    </Text>
                  </View>
                </If>
              </View>
              <Text class="text-[10.5px] text-muted-foreground">
                通过 GitHub Releases (meritozh/omnia) 检查并安装更新
              </Text>
            </View>
            <Button
              testID="check-updates"
              busy={checkingUpdate()}
              disabled={checkingUpdate() || downloadingUpdate()}
              onPress={() => void checkForUpdates(false)}
              class="h-8 rounded-(--radius-control) border border-border bg-background px-3 hover:bg-secondary disabled:opacity-45"
            >
              <Text class="text-[11.5px] font-medium text-foreground">
                {checkingUpdate() ? "检查中…" : "检查更新…"}
              </Text>
            </Button>
          </View>

          <If when={upd()}>
            <View class="gap-2 border-t border-border pt-2">
              <If when={upd()?.notes}>
                <Text class="line-clamp-4 text-[10.5px] text-muted-foreground">
                  {upd()?.notes ?? ""}
                </Text>
              </If>

              <If when={downloadingUpdate()}>
                <View class="gap-1.5">
                  <View class="flex-row items-center justify-between gap-2">
                    <Text class="text-[11px] text-muted-foreground">
                      正在下载更新… {updateDownloadPct()}%
                    </Text>
                    <Button
                      testID="cancel-update"
                      onPress={cancelUpdateDownload}
                      class="h-6 rounded-(--radius-control) px-2 hover:bg-secondary"
                    >
                      <Text class="text-[10.5px] text-muted-foreground">取消</Text>
                    </Button>
                  </View>
                  <Progress
                    value={updateDownloadPct()}
                    accessibilityLabel="更新下载进度"
                    trackClass="h-1.5 overflow-hidden rounded-full bg-muted"
                    indicatorClass="h-full rounded-full bg-primary"
                  />
                </View>
              </If>

              <If when={!downloadingUpdate() && updateInstallQueued()}>
                <View class="gap-1.5">
                  <Text class="text-[11px] text-success">
                    更新已准备就绪，将在退出 Omnia 时自动安装
                  </Text>
                  <Button
                    testID="update-restart"
                    onPress={() => void downloadAndInstallUpdate(false)}
                    class="h-8 items-center justify-center rounded-(--radius-control) bg-primary px-3 hover:opacity-90"
                  >
                    <Text class="text-[11.5px] font-semibold text-primary-foreground">
                      立即更新并重启
                    </Text>
                  </Button>
                </View>
              </If>

              <If when={!downloadingUpdate() && !updateInstallQueued() && upd()?.canInstall}>
                <View class="flex-row items-center gap-1.5">
                  <Button
                    testID="update-restart"
                    onPress={() => void downloadAndInstallUpdate(false)}
                    class="h-8 flex-1 items-center justify-center rounded-(--radius-control) bg-primary px-3 hover:opacity-90"
                  >
                    <Text class="text-[11.5px] font-semibold text-primary-foreground">
                      下载并重启更新
                    </Text>
                  </Button>
                  <Button
                    testID="update-on-quit"
                    onPress={() => void downloadAndInstallUpdate(true)}
                    class="h-8 items-center justify-center rounded-(--radius-control) border border-border bg-background px-2.5 hover:bg-secondary"
                  >
                    <Text class="text-[11px] font-medium text-foreground">退出时安装</Text>
                  </Button>
                </View>
              </If>

              <If when={!downloadingUpdate() && upd() && !upd()?.canInstall}>
                <Button
                  testID="open-update-url"
                  onPress={() => void openUpdateDownloadUrl()}
                  class="h-8 items-center justify-center rounded-(--radius-control) bg-primary px-3 hover:opacity-90"
                >
                  <Text class="text-[11.5px] font-semibold text-primary-foreground">
                    前往发布页下载
                  </Text>
                </Button>
              </If>
            </View>
          </If>
        </Section>

        {/* System Settings Shortcuts */}
        <Section title="macOS 系统权限快捷入口">
          <View class="flex-row gap-2">
            <Button
              onPress={openAccessibilitySettings}
              class="h-8 flex-1 items-center justify-center rounded-(--radius-control) border border-border bg-background hover:bg-secondary"
            >
              <Text class="text-[11.5px] font-medium text-foreground">辅助功能设置</Text>
            </Button>
            <Button
              onPress={openMicrophoneSettings}
              class="h-8 flex-1 items-center justify-center rounded-(--radius-control) border border-border bg-background hover:bg-secondary"
            >
              <Text class="text-[11.5px] font-medium text-foreground">麦克风设置</Text>
            </Button>
          </View>
        </Section>
      </Scroll>
    </View>
  );
}

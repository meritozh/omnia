import { Scroll, Text, View } from "nsh";
import { Button, Input, Select, Switch, type SelectItem } from "nsh/base";
import {
  availableUpdate,
  clearHistory,
  config,
  copyText,
  magpie,
  notice,
  openAccessibilitySettings,
  openMagpieApp,
  openMicrophoneSettings,
  perms,
  refreshMagpie,
  refreshPermissions,
  refreshingMagpie,
  requestAccessibility,
  requestMicrophone,
  runSandboxConvert,
  sandboxBusy,
  sandboxError,
  sandboxInput,
  sandboxOutput,
  screen,
  snapshot,
  sortedPinyinModels,
  sortedVoiceModels,
  triggerKeyLabel,
  updateConfig,
} from "../store/omniaStore";

function StatusBadge(props: { label: string; tone: "success" | "warning" | "danger" | "info" | "muted" }) {
  const styles = () => {
    switch (props.tone) {
      case "success":
        return "bg-success-soft text-success";
      case "warning":
        return "bg-warning-soft text-warning";
      case "danger":
        return "bg-danger-soft text-danger";
      case "info":
        return "bg-info-soft text-info";
      default:
        return "bg-secondary text-muted-foreground";
    }
  };
  return (
    <View class={`rounded-full px-2 py-0.5 ${styles()}`}>
      <Text class="text-[10.5px] font-semibold">{props.label}</Text>
    </View>
  );
}

function CardBox(props: { children: any }) {
  return (
    <View class="gap-2.5 rounded-(--radius-card) border border-border bg-card p-3">
      {props.children}
    </View>
  );
}

export function MainView() {
  const cfg = () => config();
  const st = () => snapshot();
  const mp = () => magpie();
  const pm = () => perms();

  const needsPermission = () => !pm().accessibility || !pm().microphoneGranted;

  const statusBadge = (): { label: string; tone: "success" | "warning" | "danger" | "info" | "muted" } => {
    if (!cfg().enabled) return { label: "已暂停", tone: "muted" };
    if (!pm().accessibility) return { label: "需辅助功能权限", tone: "warning" };
    switch (st().phase) {
      case "recording":
        return { label: "录音中", tone: "danger" };
      case "transcribing":
        return { label: "语音识别中", tone: "info" };
      case "converting":
        return { label: "拼音转换中", tone: "info" };
      default:
        return st().listening
          ? { label: "监听中", tone: "success" }
          : { label: "等待监听", tone: "warning" };
    }
  };

  const voiceModelItems = (): SelectItem[] => {
    const models = sortedVoiceModels();
    const items: SelectItem[] = models.map((m) => ({
      value: m.id,
      title: m.supportsAudioTranscription
        ? `[ASR] ${m.displayName}`
        : m.supportsAudioChat
          ? `[Audio] ${m.displayName}`
          : m.displayName,
      group: m.ownedBy || "Magpie",
    }));
    const current = cfg().voiceModel;
    if (current && !items.some((i) => i.value === current)) {
      items.unshift({ value: current, title: current, group: "自定义" });
    }
    return items;
  };

  const pinyinModelItems = (): SelectItem[] => {
    const models = sortedPinyinModels();
    const items: SelectItem[] = models.map((m) => ({
      value: m.id,
      title: m.displayName,
      group: m.ownedBy || "Magpie",
    }));
    const current = cfg().pinyinModel;
    if (current && !items.some((i) => i.value === current)) {
      items.unshift({ value: current, title: current, group: "自定义" });
    }
    return items;
  };

  const keyName = () => triggerKeyLabel(cfg().triggerKey);
  const holdSec = () => (cfg().holdThresholdMs / 1000).toFixed(1).replace(/\.0$/, "");

  return (
    <View class="flex-1 bg-background">
      {/* Header */}
      <View class="flex-row items-center justify-between border-b border-border bg-card px-3.5 py-3">
        <View class="flex-row items-center gap-2">
          <Text class="text-[15px] font-bold text-foreground">Omnia</Text>
          <StatusBadge label={statusBadge().label} tone={statusBadge().tone} />
        </View>
        <View class="flex-row items-center gap-2">
          <If when={availableUpdate()}>
            <Button
              testID="update-available-pill"
              accessibilityLabel="查看可用更新"
              onPress={() => screen.set("settings")}
              class="h-6 rounded-full bg-info-soft px-2 hover:opacity-85"
            >
              <Text class="text-[10.5px] font-semibold text-info">
                v{availableUpdate()?.version}
              </Text>
            </Button>
          </If>
          <Switch
            checked={cfg().enabled}
            accessibilityLabel="启用全局快捷键监听"
            onChange={({ checked }) => updateConfig({ enabled: checked })}
            trackClass="h-5 w-9 rounded-full bg-input p-0.5 checked:bg-primary"
            thumbClass="size-4 rounded-full bg-card"
          />
          <Button
            testID="open-settings"
            accessibilityLabel="打开设置"
            onPress={() => screen.set("settings")}
            class="h-7 rounded-(--radius-control) border border-border bg-secondary px-2.5 hover:bg-accent"
          >
            <Text class="text-[11.5px] font-medium text-foreground">设置</Text>
          </Button>
        </View>
      </View>

      <Scroll class="flex-1" contentStyle={{ padding: 12, gap: 10 }}>
        {/* Toast Notice */}
        <If when={notice().length > 0}>
          <View class="rounded-(--radius-control) bg-info-soft px-3 py-1.5">
            <Text class="text-[11.5px] font-medium text-info">{notice()}</Text>
          </View>
        </If>

        {/* Permissions Alert Card */}
        <If when={needsPermission()}>
          <CardBox>
            <View class="flex-row items-center justify-between">
              <Text class="text-[12.5px] font-semibold text-foreground">系统权限引导</Text>
              <Button
                onPress={refreshPermissions}
                class="h-6 rounded-(--radius-control) bg-secondary px-2 hover:bg-accent"
              >
                <Text class="text-[10.5px] font-medium text-foreground">重新检测</Text>
              </Button>
            </View>

            <If when={!pm().accessibility}>
              <View class="flex-row items-center justify-between gap-2 rounded-(--radius-control) bg-warning-soft px-2.5 py-2">
                <View class="flex-1 gap-0.5">
                  <Text class="text-[11.5px] font-semibold text-warning">辅助功能（必需）</Text>
                  <Text class="text-[10.5px] text-muted-foreground">
                    用于全局监听 {keyName()} 及原地替换/插入文本
                  </Text>
                </View>
                <View class="flex-row gap-1.5">
                  <Button
                    onPress={requestAccessibility}
                    class="h-6 rounded-(--radius-control) bg-primary px-2"
                  >
                    <Text class="text-[10.5px] font-medium text-primary-foreground">授权</Text>
                  </Button>
                  <Button
                    onPress={openAccessibilitySettings}
                    class="h-6 rounded-(--radius-control) border border-border bg-card px-2"
                  >
                    <Text class="text-[10.5px] text-foreground">设置</Text>
                  </Button>
                </View>
              </View>
            </If>

            <If when={!pm().microphoneGranted}>
              <View class="flex-row items-center justify-between gap-2 rounded-(--radius-control) bg-warning-soft px-2.5 py-2">
                <View class="flex-1 gap-0.5">
                  <Text class="text-[11.5px] font-semibold text-warning">麦克风（语音输入必需）</Text>
                  <Text class="text-[10.5px] text-muted-foreground">
                    长按 {keyName()} ≥ {holdSec()}s 时采集人声
                  </Text>
                </View>
                <View class="flex-row gap-1.5">
                  <Button
                    onPress={requestMicrophone}
                    class="h-6 rounded-(--radius-control) bg-primary px-2"
                  >
                    <Text class="text-[10.5px] font-medium text-primary-foreground">授权</Text>
                  </Button>
                  <Button
                    onPress={openMicrophoneSettings}
                    class="h-6 rounded-(--radius-control) border border-border bg-card px-2"
                  >
                    <Text class="text-[10.5px] text-foreground">设置</Text>
                  </Button>
                </View>
              </View>
            </If>
          </CardBox>
        </If>

        {/* Magpie Gateway Status Card */}
        <CardBox>
          <View class="flex-row items-center justify-between gap-2">
            <View class="flex-1 gap-0.5">
              <View class="flex-row items-center gap-1.5">
                <Text class="text-[12.5px] font-semibold text-foreground">Magpie 统一模型网关</Text>
                <StatusBadge
                  label={mp().running ? `已连接 · ${mp().models.length} 模型` : "未连接"}
                  tone={mp().running ? "success" : "danger"}
                />
              </View>
              <Text class="text-[10.5px] text-muted-foreground font-mono">
                {mp().gatewayUrl || "http://127.0.0.1:3425"}
                {mp().version ? ` · v${mp().version}` : ""}
              </Text>
            </View>
            <View class="flex-row gap-1.5">
              <Button
                busy={refreshingMagpie()}
                onPress={refreshMagpie}
                class="h-7 rounded-(--radius-control) border border-border bg-secondary px-2 hover:bg-accent"
              >
                <Text class="text-[11px] font-medium text-foreground">刷新</Text>
              </Button>
              <Button
                onPress={openMagpieApp}
                class="h-7 rounded-(--radius-control) border border-border bg-card px-2 hover:bg-secondary"
              >
                <Text class="text-[11px] font-medium text-foreground">打开</Text>
              </Button>
            </View>
          </View>
          <If when={!mp().running && mp().lastError.length > 0}>
            <Text class="text-[10.5px] text-danger">{mp().lastError}</Text>
          </If>
        </CardBox>

        {/* Dual-Mode Gesture Guide + Voice Card */}
        <CardBox>
          <View class="flex-row items-center justify-between">
            <View class="gap-0.5">
              <Text class="text-[12.5px] font-semibold text-foreground">语音输入（参考 Hex）</Text>
              <Text class="text-[10.5px] text-muted-foreground">
                长按 {keyName()} ≥ {holdSec()}s 开始说话，松开自动识别并上屏
              </Text>
            </View>
            <StatusBadge label={`长按 ≥ ${holdSec()}s`} tone="danger" />
          </View>

          <View class="gap-1.5">
            <Text class="text-[11px] font-medium text-muted-foreground">语音识别模型（通过 Magpie 路由）</Text>
            <Select
              items={voiceModelItems()}
              value={cfg().voiceModel}
              accessibilityLabel="选择语音识别模型"
              onChange={({ value }) => {
                if (value !== null) updateConfig({ voiceModel: value });
              }}
              popupClass="max-h-56 rounded-(--radius-card) border border-border bg-popover p-1"
              listClass="gap-0.5"
              itemClass="rounded-md px-2.5 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary selected:font-semibold"
              groupClass="px-2 pt-1.5 pb-0.5 text-[10px] font-semibold text-muted-foreground"
              trigger={
                <View class="h-8 flex-row items-center justify-between gap-2 rounded-(--radius-control) border border-border bg-background px-2.5 hover:bg-secondary">
                  <Text class="flex-1 truncate text-[11.5px] font-medium text-foreground">
                    {voiceModelItems().find((i) => i.value === cfg().voiceModel)?.title ??
                      (cfg().voiceModel || "请选择 Magpie 模型…")}
                  </Text>
                  <Text class="text-[10px] text-muted-foreground">▾</Text>
                </View>
              }
            />
          </View>

          <View class="flex-row gap-2">
            <View class="flex-1 gap-1">
              <Text class="text-[10.5px] text-muted-foreground">接口协议</Text>
              <Select
                items={[
                  { value: "auto", title: "自动识别" },
                  { value: "audio_transcriptions", title: "/audio/transcriptions" },
                  { value: "chat_audio", title: "Chat input_audio" },
                ]}
                value={cfg().voiceProtocol}
                accessibilityLabel="语音接口协议"
                onChange={({ value }) => {
                  if (value !== null) updateConfig({ voiceProtocol: value });
                }}
                popupClass="rounded-(--radius-card) border border-border bg-popover p-1"
                listClass="gap-0.5"
                itemClass="rounded-md px-2 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary"
                trigger={
                  <View class="h-7 flex-row items-center justify-between rounded-(--radius-control) border border-border bg-background px-2">
                    <Text class="truncate text-[11px] text-foreground">
                      {cfg().voiceProtocol === "audio_transcriptions"
                        ? "/audio/transcriptions"
                        : cfg().voiceProtocol === "chat_audio"
                          ? "Chat input_audio"
                          : "自动识别"}
                    </Text>
                    <Text class="text-[10px] text-muted-foreground">▾</Text>
                  </View>
                }
              />
            </View>
            <View class="w-28 gap-1">
              <Text class="text-[10.5px] text-muted-foreground">识别语种</Text>
              <Select
                items={[
                  { value: "auto", title: "中英自动" },
                  { value: "zh", title: "中文优先" },
                  { value: "en", title: "English" },
                ]}
                value={cfg().voiceLanguage}
                accessibilityLabel="语音识别语种"
                onChange={({ value }) => {
                  if (value !== null) updateConfig({ voiceLanguage: value });
                }}
                popupClass="rounded-(--radius-card) border border-border bg-popover p-1"
                listClass="gap-0.5"
                itemClass="rounded-md px-2 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary"
                trigger={
                  <View class="h-7 flex-row items-center justify-between rounded-(--radius-control) border border-border bg-background px-2">
                    <Text class="truncate text-[11px] text-foreground">
                      {cfg().voiceLanguage === "zh"
                        ? "中文优先"
                        : cfg().voiceLanguage === "en"
                          ? "English"
                          : "中英自动"}
                    </Text>
                    <Text class="text-[10px] text-muted-foreground">▾</Text>
                  </View>
                }
              />
            </View>
          </View>
        </CardBox>

        {/* Pinyin Smart Conversion Card */}
        <CardBox>
          <View class="flex-row items-center justify-between">
            <View class="gap-0.5">
              <Text class="text-[12.5px] font-semibold text-foreground">智能拼音转换（参考 UnimeType）</Text>
              <Text class="text-[10.5px] text-muted-foreground">
                英文键盘直打拼音，短按 {keyName()} 原地转为中文并保留英文
              </Text>
            </View>
            <StatusBadge label="短按" tone="info" />
          </View>

          <View class="gap-1.5">
            <Text class="text-[11px] font-medium text-muted-foreground">拼音转换模型（建议选低延迟小模型）</Text>
            <Select
              items={pinyinModelItems()}
              value={cfg().pinyinModel}
              accessibilityLabel="选择拼音转换模型"
              onChange={({ value }) => {
                if (value !== null) updateConfig({ pinyinModel: value });
              }}
              popupClass="max-h-56 rounded-(--radius-card) border border-border bg-popover p-1"
              listClass="gap-0.5"
              itemClass="rounded-md px-2.5 py-1.5 text-xs text-popover-foreground hover:bg-secondary selected:bg-secondary selected:font-semibold"
              groupClass="px-2 pt-1.5 pb-0.5 text-[10px] font-semibold text-muted-foreground"
              trigger={
                <View class="h-8 flex-row items-center justify-between gap-2 rounded-(--radius-control) border border-border bg-background px-2.5 hover:bg-secondary">
                  <Text class="flex-1 truncate text-[11.5px] font-medium text-foreground">
                    {pinyinModelItems().find((i) => i.value === cfg().pinyinModel)?.title ??
                      (cfg().pinyinModel || "请选择 Magpie 模型…")}
                  </Text>
                  <Text class="text-[10px] text-muted-foreground">▾</Text>
                </View>
              }
            />
          </View>

          {/* Inline Sandbox */}
          <View class="gap-1.5 pt-1">
            <Text class="text-[10.5px] text-muted-foreground">快速测试（回车或点转换）</Text>
            <View class="flex-row items-center gap-1.5">
              <View class="flex-1">
                <Input
                  value={sandboxInput()}
                  placeholder="输入一段拼音，如 ni hao Figma"
                  testID="sandbox-input"
                  accessibilityLabel="拼音测试输入框"
                  onChange={({ value }) => sandboxInput.set(value)}
                  onSubmit={() => runSandboxConvert()}
                  class="h-8 rounded-(--radius-control) border border-border bg-background px-2.5 text-[11.5px] text-foreground"
                />
              </View>
              <Button
                testID="sandbox-convert"
                busy={sandboxBusy()}
                disabled={sandboxBusy() || !mp().running}
                onPress={runSandboxConvert}
                class="h-8 rounded-(--radius-control) bg-primary px-3 hover:opacity-90 disabled:opacity-45"
              >
                <Text class="text-[11.5px] font-semibold text-primary-foreground">
                  {sandboxBusy() ? "转换中" : "转换"}
                </Text>
              </Button>
            </View>
            <If when={sandboxOutput().length > 0}>
              <View class="flex-row items-center justify-between gap-2 rounded-(--radius-control) bg-secondary px-2.5 py-1.5">
                <Text class="flex-1 text-[11.5px] text-foreground">{sandboxOutput()}</Text>
                <Button
                  onPress={() => copyText(sandboxOutput())}
                  class="h-6 rounded-(--radius-control) bg-card px-2 border border-border"
                >
                  <Text class="text-[10px] text-foreground">复制</Text>
                </Button>
              </View>
            </If>
            <If when={sandboxError().length > 0}>
              <Text class="text-[10.5px] text-danger">{sandboxError()}</Text>
            </If>
          </View>
        </CardBox>

        {/* Recent History Card */}
        <CardBox>
          <View class="flex-row items-center justify-between">
            <Text class="text-[12.5px] font-semibold text-foreground">最近输出</Text>
            <If when={st().history.length > 0}>
              <Button
                onPress={clearHistory}
                class="h-6 rounded-(--radius-control) px-2 hover:bg-secondary"
              >
                <Text class="text-[10.5px] text-muted-foreground">清空</Text>
              </Button>
            </If>
          </View>

          <If when={st().history.length === 0}>
            <Text class="py-2 text-center text-[11px] text-muted-foreground">
              暂无记录。在任意应用中短按 {keyName()} 转拼音，或长按 ≥ {holdSec()}s 语音输入。
            </Text>
          </If>

          <View class="gap-1.5">
            {st().history.slice(0, 5).map((item) => (
              <View class="gap-1 rounded-(--radius-control) border border-border bg-background px-2.5 py-2">
                <View class="flex-row items-center justify-between gap-2">
                  <View class="flex-row items-center gap-1.5">
                    <StatusBadge
                      label={item.kind === "voice" ? "语音" : "拼音"}
                      tone={item.kind === "voice" ? "danger" : "info"}
                    />
                    <Text class="text-[10px] text-muted-foreground font-mono">
                      {item.latencyMs}ms
                    </Text>
                  </View>
                  <Button
                    onPress={() => copyText(item.outputText)}
                    class="h-5 rounded px-1.5 hover:bg-secondary"
                  >
                    <Text class="text-[10px] text-muted-foreground">复制</Text>
                  </Button>
                </View>
                <Text class="line-clamp-2 text-[11.5px] text-foreground">
                  {item.outputText}
                </Text>
              </View>
            ))}
          </View>
        </CardBox>
      </Scroll>
    </View>
  );
}

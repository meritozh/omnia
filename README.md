# Omnia

Omnia 是一个基于 [nsh.dev](https://nsh.dev)（Rust 原生能力 + TSX 原生界面）的 macOS 菜单栏复合输入应用，整合两项核心输入能力，并通过本地 **Magpie** 网关统一路由所有本地/云端模型：

1. **语音输入（参考 `anomalyco/hex`）**：长按 `Right Option (右 ⌥)` ≥ 1 秒开始录音，松开自动通过 Magpie 识别语音并写入当前光标位置（录音中按 `Esc` 取消）。
2. **智能拼音转换（参考 `unimetype.com`）**：保持英文 QWERTY 键盘布局直打拼音（支持中英混排，如 `zhe ban poster zai Figma li tiao hao le`），短按 `Right Option (右 ⌥)` 即原地转换为中文并保留英文词与格式。

> 两种模式由同一个 `Right Option` 键的状态机互斥驱动：短按 (< 1s) 仅触发拼音转换，长按 (≥ 1s) 仅进入语音输入，组合键（如 `Right Option + Space`）自动放行不误触发。

## 架构概览

- **`ext/omnia-native/`**（Rust `nshm` 原生模块）：
  - `hotkey.rs`：macOS `CGEventTap` 全局按键监听与双模互斥状态机 + 被动 ASCII 输入缓冲兜底
  - `audio.rs`：基于 `cpal` + `hound` 的 16kHz 单声道内存 WAV 录音与实时音量电平
  - `text_io.rs`：基于 macOS Accessibility API (`AXUIElement`) 的光标前拼音片段提取、原地替换与剪贴板无损恢复 `Cmd+V` 注入
  - `magpie.rs`：自动发现本机 Magpie 网关（`~/.config/magpie/gateway.json` / `magpie status --json`）、同步 `/v1/models`、支持 `/v1/audio/transcriptions` 与多模态 `input_audio` 语音识别、以及 `/v1/chat/completions` 拼音转中文
  - `permissions.rs`：macOS 辅助功能与麦克风权限检测与一键引导
  - `service.rs`：统一运行时协调器与持久化配置（`~/.config/omnia/config.json`）
- **`App.tsx` + `src/`**（TSX UI）：
  - 纯菜单栏托盘应用（`macos.activationPolicy: "accessory"`，不显示 Dock 图标；无边框浮层面板锚定在菜单栏图标下方，点击外部或按 `Esc` 自动收起，支持登录自启）
  - 完整接入 `nsh/updater`（启动静默检查、菜单栏右键原生更新弹窗、设置页内联下载进度 / 取消 / 重启安装 / 退出时安装）
  - 无焦点、透明、全空间悬浮状态条（`HudOverlay`）

## 开发与运行

```bash
# 类型与 Rust 检查
nsh check

# 运行 Rust 单元测试 + nsh 无头 UI 测试
nsh test

# 本地热重载运行（或使用 shipit dev）
nsh dev
shipit dev

# 本地打包、签名与安装
shipit ship --platform macos --channel development --install

# 发布带 nsh-updater (latest.json) 的 macOS 安装包
shipit ship --platform macos --channel developer-id
```

## 自动更新（`nsh-updater`）

Omnia 已接入 NSH 内置的 `nsh-updater`（配置见 `nsh.json` 的 `"updater": { "github": "meritozh/omnia" }`）：
- 启动后在打包版本中自动静默检查 GitHub Releases 更新；
- 菜单栏右键菜单与设置页提供「检查更新…」入口，调用原生更新弹窗下载并重启安装；
- 通过 `shipit` 发布时会自动打包平台归档并生成 `latest.json`（配置 `NSH_UPDATER_KEY` 时一并生成签名）。

## 权限说明

首次运行时请在面板引导中开启以下两项 macOS 权限：
- **辅助功能（Accessibility）**：用于全局监听 `Right Option` 与跨应用读写/注入文本。
- **麦克风（Microphone）**：用于长按 `Right Option` 语音输入。

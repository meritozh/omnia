import { expect, open, test } from "nsh/test";

test("Omnia tray panel renders dual-mode cards, Magpie gateway, and checks updates in settings", async () => {
  const app = await open("./App.tsx", {
    platform: "macos",
    width: 400,
    height: 640,
  });

  expect(app.shows("text:Omnia")).toBe(true);
  expect(app.shows("text:Magpie 统一模型网关")).toBe(true);
  expect(app.shows("text:语音输入（参考 Hex）")).toBe(true);
  expect(app.shows("text:智能拼音转换（参考 UnimeType）")).toBe(true);

  await app.press("id:open-settings");
  await app.waitFor("text:Omnia 设置");
  expect(app.shows("text:快捷键与触发判定")).toBe(true);
  expect(app.shows("text:长按进入语音识别阈值")).toBe(true);
  expect(app.shows("text:Magpie 网关连接")).toBe(true);
  expect(app.shows("text:登录时自动启动")).toBe(true);
  expect(app.shows("text:软件更新")).toBe(true);
  expect(app.shows("id:check-updates")).toBe(true);

  await app.press("id:check-updates");
  await app.waitFor("id:settings-notice");
  expect(app.shows("text:Omnia 已是最新版本")).toBe(true);

  await app.press("id:back-main");
  await app.waitFor("text:Magpie 统一模型网关");
  expect(app.shows("id:sandbox-convert")).toBe(true);
});

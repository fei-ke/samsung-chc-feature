import { chromium } from "playwright";
import { preview } from "vite";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { parse } from "yaml";
const server = await preview({ preview: { host: "127.0.0.1", port: 0 } });
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const p = await browser.newPage({
    viewport: { width: 375, height: 812 },
    colorScheme: "light",
  });
  p.setDefaultTimeout(3500);
  const errors = [];
  p.on("pageerror", (e) => errors.push(e.message));
  let live = readFileSync("../config.yml", "utf8"),
    backup = "",
    upload = "",
    stopped = "";
  const path = "/data/adb/samsung-chc-feature/.upload.abcdefgh";
  await p.exposeFunction("runMock", (cmd) => {
    let stdout = "";
    if (cmd.includes(" && printf ."))
      stdout = Buffer.from(
        (cmd.includes(" backup ") ? backup : live) + ".",
      ).toString("base64");
    else if (cmd.includes("mktemp")) {
      upload = "";
      stdout = path;
    } else if (cmd.startsWith("printf %s ")) upload += cmd.split("'")[1];
    else if (cmd.startsWith("base64 -d")) {
      const bytes = Buffer.from(upload, "base64");
      assert.equal(bytes.length, Number(cmd.split(" ").at(-1)));
      const [before, after] = bytes.toString().split("\0");
      if (before !== live) return [1, "", "配置已被外部修改，请重新加载"];
      backup = live;
      live = after;
    } else if (cmd.startsWith("pm ")) stdout = "package:com.test.example";
    else if (cmd.startsWith("am ")) stopped = cmd.split(" ").at(-1);
    else assert.equal(cmd, "rm -f " + path);
    return [0, stdout, ""];
  });
  await p.addInitScript(() => {
    window.ksu = {
      exec: async (cmd, opts, cb) => window[cb](...(await window.runMock(cmd))),
      getPackagesInfo: () =>
        JSON.stringify([
          { packageName: "com.test.example", appLabel: "示例应用" },
        ]),
    };
  });
  await p.goto(server.resolvedUrls.local[0]);
  const click = (text) => p.getByText(text, { exact: true }).first().click();
  const toggle = p.getByRole("switch", { name: "相机" });
  await toggle.waitFor();
  const checkWidth = async () =>
    assert.ok(
      await p.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  await checkWidth();
  if (process.env.SHOTS)
    await p.screenshot({ path: process.env.SHOTS + "/home.png" });
  const cdp = await p.context().newCDPSession(p);
  const historyIndex = async () =>
    (await cdp.send("Page.getNavigationHistory")).currentIndex;
  const initialIndex = await historyIndex();
  const systemBack = () => p.goBack();
  const dialog = p.getByRole("dialog");
  const home = async () => {
    await toggle.waitFor();
    assert.equal(await historyIndex(), initialIndex);
    assert.equal(await p.evaluate(() => history.state.chcDepth), 0);
  };
  await p.locator(".app").nth(1).click();
  await click("删除配置");
  await systemBack();
  await dialog.waitFor({ state: "hidden" });
  await p.getByRole("switch", { name: "启用 Hook" }).click();
  await systemBack();
  await dialog.waitFor();
  await systemBack();
  await dialog.waitFor({ state: "hidden" });
  assert.equal(
    await p
      .getByRole("switch", { name: "启用 Hook" })
      .getAttribute("aria-checked"),
    "false",
  );
  await p.getByLabel("返回").click();
  await click("放弃修改");
  await home();
  await click("公共配置");
  await p.getByText("chc_properties").click();
  await p.getByLabel("属性值").first().fill("draft");
  await systemBack();
  await click("放弃修改");
  await p.getByText("chc_properties").waitFor();
  await systemBack();
  await home();
  await toggle.click();
  await p.getByText("配置已保存").waitFor();
  assert.equal(parse(live).spoof["com.sec.android.app.camera"].enabled, false);
  await click("恢复上次备份");
  await click("确认恢复");
  await toggle.waitFor();
  assert.equal(
    parse(live).spoof["com.sec.android.app.camera"].enabled,
    undefined,
  );
  await p.getByLabel("重新加载").click();
  await toggle.waitFor();
  await click("添加应用");
  await p.getByPlaceholder("搜索应用名称或输入包名").fill("示例");
  await p.getByText("com.test.example").click();
  await systemBack();
  await p.getByPlaceholder("搜索应用名称或输入包名").waitFor();
  assert.equal(
    await p.getByPlaceholder("搜索应用名称或输入包名").inputValue(),
    "示例",
  );
  await p.getByText("com.test.example").click();
  await click("仅主进程");
  await p.locator("select").first().selectOption("chc");
  await click("覆盖");
  await p.getByLabel("属性值").first().fill("test");
  const floating = p.locator("h2:has-text('floating_features') + section");
  await floating.getByText("添加键值对").click();
  await floating.getByLabel("属性名").fill("SEC_FLOATING_FEATURE_TEST");
  await floating.getByLabel("属性值").fill("true");
  await checkWidth();
  if (process.env.SHOTS)
    await p.screenshot({ path: process.env.SHOTS + "/detail.png" });
  await click("保存");
  await home();
  assert.equal(
    parse(live, { merge: true }).spoof["com.test.example"].properties[
      "ro.csc.country_code"
    ],
    "test",
  );
  assert.equal(
    parse(live).spoof["com.test.example"].floating_features
      .SEC_FLOATING_FEATURE_TEST,
    "true",
  );
  await click("强制停止 (1)");
  await click("强制停止");
  await p.getByText("已停止，请重新打开应用").waitFor();
  assert.equal(stopped, "com.test.example");
  await click("添加应用");
  await p.getByPlaceholder("搜索应用名称或输入包名").fill("system_server");
  await click("android");
  await click("仅主进程");
  await p.locator("select").first().selectOption("chc");
  await click("保存");
  await home();
  await p.getByText("Android 系统框架配置已修改，请重启手机生效。").waitFor();
  assert.deepEqual(parse(live).spoof.android.process, ["system_server"]);
  assert.equal(await p.getByText(/强制停止/).count(), 0);
  await p.locator(".app").filter({ hasText: "Android 系统框架" }).click();
  assert.equal(await p.getByText(/强制停止/).count(), 0);
  assert.equal(await p.getByLabel("仅主进程").isChecked(), true);
  await systemBack();
  await home();
  const openGlobal = () => p.getByRole("button", { name: /全局配置/ }).click();
  await openGlobal();
  const globalSwitch = p.getByRole("switch", { name: "启用全局覆盖" });
  const initialGlobal = parse(live, { merge: true }).global;
  const initiallyEnabled = !!initialGlobal && initialGlobal.enabled !== false;
  assert.equal(
    await globalSwitch.getAttribute("aria-checked"),
    String(initiallyEnabled),
  );
  assert.equal(await p.getByText(/强制停止|Build 属性|进程范围/).count(), 0);
  if (!initiallyEnabled) await globalSwitch.click();
  await p.locator("select").first().selectOption("chc");
  await floating.getByText("添加键值对").click();
  await floating.getByLabel("属性名").last().fill("SEC_FLOATING_FEATURE_TEST");
  await floating.getByLabel("属性值").last().fill("TRUE");
  await checkWidth();
  await click("保存");
  await home();
  await p.getByText("配置已修改，请重启手机生效", { exact: true }).waitFor();
  assert.equal(parse(live).global.enabled, true);
  assert.deepEqual(parse(live, { merge: true }).global.floating_features, {
    ...initialGlobal?.floating_features,
    SEC_FLOATING_FEATURE_TEST: "TRUE",
  });
  assert.equal(
    parse(live).global.floating_features.SEC_FLOATING_FEATURE_TEST,
    "TRUE",
  );
  assert.equal(await p.getByText(/强制停止/).count(), 0);
  await openGlobal();
  await globalSwitch.click();
  await systemBack();
  await click("放弃修改");
  await home();
  await openGlobal();
  assert.equal(await globalSwitch.getAttribute("aria-checked"), "true");
  await globalSwitch.click();
  await click("保存");
  await home();
  assert.equal(parse(live).global.enabled, false);
  assert.equal(
    parse(live).global.floating_features.SEC_FLOATING_FEATURE_TEST,
    "TRUE",
  );
  await p.emulateMedia({ colorScheme: "dark" });
  await click("公共配置");
  await p.getByText("chc_properties", { exact: false }).click();
  await p.getByLabel("属性值").first().fill("修改后");
  await click("保存");
  await home();
  assert.equal(parse(live).chc_properties["ro.csc.country_code"], "修改后");
  await click("YAML 配置编辑器");
  await p.getByLabel("YAML 配置").fill("spoof: []");
  await click("保存");
  await p.getByRole("alert").waitFor();
  await click("取消");
  await dialog.getByText("取消").click();
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await p.getByLabel("YAML 配置").inputValue(), "spoof: []");
  await systemBack();
  await click("放弃修改");
  await home();
  await click("YAML 配置编辑器");
  await systemBack();
  await home();
  live += "\n# 外部编辑";
  await toggle.click();
  await p.getByText("配置已被外部修改，请重新加载").waitFor();
  assert.deepEqual(errors, []);
  console.log("Mobile WebUI smoke test passed");
} finally {
  await browser?.close();
  server.httpServer.close();
}

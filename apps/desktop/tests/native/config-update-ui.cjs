/** UI-only driver for the disposable Windows upgrade test. */
const { chromium } = require("playwright-core");
const { setTimeout: delay } = require("node:timers/promises");
const assert = require("node:assert/strict");
const [port, target, action] = process.argv.slice(2);

async function main() {
  assert.equal(process.env.RUNNER_ENVIRONMENT, "github-hosted");
  assert.ok(["later", "install"].includes(action));
  const endpoint = "http://127.0.0.1:" + Number(port);
  const deadline = Date.now() + 45000;
  let browser;
  while (!browser) {
    try {
      browser = await chromium.connectOverCDP(endpoint, { timeout: 4000 });
    } catch (error) {
      if (Date.now() > deadline) throw error;
      await delay(500);
    }
  }
  try {
    const context = browser.contexts()[0];
    const page = context.pages()[0] ?? (await context.waitForEvent("page"));
    const dialog = page.getByRole("dialog").filter({
      hasText: "发现新版本 v" + target,
    });
    try {
      await dialog.waitFor({ state: "visible", timeout: 55000 });
    } catch (error) {
      await page.screenshot({ path: "startup-failed-" + action + ".png" });
      throw error;
    }
    assert.match(await dialog.innerText(), /当前为 Oceanway Config v0\.0\.1/);
    const later = dialog.getByRole("button", { name: "稍后再说", exact: true });
    const install = dialog.getByRole("button", {
      name: "立即更新",
      exact: true,
    });
    assert.ok((await later.isVisible()) && (await install.isEnabled()));
    await page.screenshot({ path: "startup-" + action + ".png" });
    if (action === "later") {
      await later.click();
      await dialog.waitFor({ state: "hidden" });
      await page.getByRole("button", { name: "软件更新" }).click();
      await page.getByRole("button", { name: "下载并安装" }).waitFor();
      assert.equal(await dialog.count(), 0);
    } else {
      // Do not click anything else. A second confirmation would stall the test.
      await install.click();
      const progress = dialog.getByRole("status");
      await progress.waitFor({ timeout: 12000 });
      console.log("PASS: one click started update", await progress.innerText());
      const finishBy = Date.now() + 600000;
      while (browser.isConnected() && !page.isClosed()) {
        if (Date.now() > finishBy) throw new Error("Updater did not exit");
        const alert = dialog.getByRole("alert");
        if (await alert.isVisible().catch(() => false)) {
          throw new Error(await alert.innerText());
        }
        await delay(500);
      }
    }
  } finally {
    await browser.close();
  }
}
main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});

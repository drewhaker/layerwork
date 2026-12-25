// Browser to native interoperability check. The pairing URL is delivered
// through a pipe. Avoid including it in error messages or screenshots.
const { chromium } = require("playwright-core");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");

let stage = "launch";
async function test() {
  const url = readFileSync(0, "utf8");
  assert.equal(new URL(url).hostname, "127.0.0.1");
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({
      viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true
    });
    page.setDefaultTimeout(7000);
    const captures = [];
    page.on("request", req => {
      const target = new URL(req.url());
      // Image previews can use blob: URLs without a network request.
      if (target.protocol !== "blob:" && target.protocol !== "data:") {
        captures.push([req.method(), target.hostname]);
      }
    });
    stage = "open page";
    await page.goto(url);
    assert.equal(new URL(page.url()).hash, "");
    assert.equal(await page.locator("#camera").getAttribute("capture"), "environment");
    if (process.env.LAYERWORK_PHONE_PREVIEW) {
      // Capture only the rendered fixture before a file is selected.
      await page.screenshot({ path: process.env.LAYERWORK_PHONE_PREVIEW });
    }
    const sample = path.join(__dirname, "../../../packaging/layerwork.png");
    const select = async (button) => {
      const choice = page.waitForEvent("filechooser");
      await page.locator(button).click();
      await (await choice).setFiles(sample);
      await page.getByRole("heading", { name: "Check your photo" }).waitFor();
      await page.locator("#send:enabled").waitFor();
    };
    stage = "camera";
    await select("#take");
    stage = "photo library";
    await select("#choose");
    stage = "before send";
    assert.deepEqual(captures, [["GET", "127.0.0.1"]]);
    stage = "send";
    await page.locator("#send").click();
    await page.getByRole("heading", { name: "Photo sent" }).waitFor();
    stage = "after send";
    assert.deepEqual(captures, [["GET", "127.0.0.1"], ["POST", "127.0.0.1"]]);
    assert.equal(await page.locator("#preview").isVisible(), false);
  } finally {
    await browser.close();
  }
}

test().catch(() => {
  console.error("Phone browser check failed during " + stage + ".");
  process.exitCode = 1;
});

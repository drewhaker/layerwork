// Browser to native interoperability check. The pairing URL is delivered
// through a pipe. Avoid including it in error messages or screenshots.
const { chromium } = require("playwright-core");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const slots = Number(process.argv[2]);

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
    assert.equal(await page.locator("main").getAttribute("data-slots"), String(slots));
    assert.equal(await page.locator("#purpose").textContent(),
      slots === 4 ? "Filament label scan" : "Design assistant");
    assert.equal(await page.locator(".brand svg title").textContent(), "Layerwork");
    assert.equal(await page.locator("#title").textContent(), "Add photos");
    assert.match(await page.locator("#capacity").textContent(),
      slots === 1 ? /one photo/ : new RegExp(`up to ${slots} photos`));
    assert.equal(await page.locator("#hint").textContent(),
      slots === 4 ? "Keep the label in focus." : "Keep the whole part in focus.");
    assert.equal(await page.locator("#more").isVisible(), false);
    assert.equal(await page.locator("#guide .label").isVisible(), slots === 4);
    assert.equal(await page.locator("#guide .part").isVisible(), slots !== 4);
    if (slots === 4 && process.env.LAYERWORK_PHONE_LABEL) {
      await page.screenshot({ path: process.env.LAYERWORK_PHONE_LABEL });
    }
    if (slots === 8 && process.env.LAYERWORK_PHONE_PREVIEW) {
      // Capture only the rendered fixture before a file is selected.
      await page.screenshot({ path: process.env.LAYERWORK_PHONE_PREVIEW });
    }
    const sample = path.join(__dirname, "../../../packaging/layerwork.png");
    const small = path.join(__dirname, "../../storage/tests/test-photo.png");
    const select = async (button, files, count) => {
      if (await page.locator(button).isHidden()) {
        await page.locator("#more").click();
        assert.equal(await page.locator("#more").getAttribute("aria-expanded"), "true");
      }
      const choice = page.waitForEvent("filechooser");
      await page.locator(button).click();
      const picker = await choice;
      assert.equal(picker.isMultiple(), button === "#choose");
      await picker.setFiles(files);
      await page.locator("#send:enabled").waitFor();
      assert.equal(await page.locator("#photos button").count(), count);
      assert.equal(await page.locator("#title").textContent(), "Review photos");
      assert.equal(await page.locator("#more").isVisible(), count < slots);
    };
    stage = "camera";
    await select("#take", small, 1);
    stage = "retake";
    await select("#retake", sample, 1);
    if (slots === 8) {
      stage = "fit eight large photos in the transfer budget";
      await page.locator("#remove").click();
      const bytes = await page.evaluate(async () => {
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 1536;
        const ctx = canvas.getContext("2d");
        const image = ctx.createImageData(1536, 1536);
        let n = 31;
        for (let i = 0; i < image.data.length; i += 4) {
          n = (Math.imul(n, 1664525) + 1013904223) >>> 0;
          image.data[i] = n >>> 8 & 255;
          image.data[i + 1] = n >>> 16 & 255;
          image.data[i + 2] = n >>> 24;
          image.data[i + 3] = 255;
        }
        ctx.putImageData(image, 0, 0);
        const jpeg = await new Promise(resolve => canvas.toBlob(resolve, "image/jpeg", 0.95));
        const list = new DataTransfer();
        for (let i = 0; i < 8; i++) {
          list.items.add(new File([jpeg], i + ".jpg", {type: "image/jpeg"}));
        }
        const library = document.getElementById("library");
        library.files = list.files;
        library.dispatchEvent(new Event("change"));
        return jpeg.size * 8;
      });
      assert.ok(bytes > 8 * 1024 * 1024);
      await page.locator("#send:enabled").waitFor({ timeout: 30000 });
      assert.match(await page.locator("#message").textContent(), /Resized/);
      assert.equal(await page.locator("#photos button").count(), 8);
    } else if (slots === 4) {
      stage = "cancel add more";
      await page.locator("#more").click();
      assert.equal(await page.locator("#choose").isVisible(), true);
      await page.locator("#more").click();
      assert.equal(await page.locator("#choose").isVisible(), false);
      assert.equal(await page.locator("#photos button").count(), 1);
      stage = "reject partial selection";
      await select("#choose", [
        { name: "good.png", mimeType: "image/png", buffer: readFileSync(sample) },
        { name: "bad.jpg", mimeType: "image/jpeg", buffer: Buffer.from("bad") }
      ], 1);
      assert.match(await page.locator("#message").textContent(), /Couldn’t add/);
      stage = "reject oversized selection";
      await select("#choose", [small, sample, small, sample], 1);
      assert.match(await page.locator("#message").textContent(), /fewer photos/);
      stage = "photo library";
      await select("#choose", [small, sample], 3);
      stage = "second camera shot";
      await select("#take", small, 4);
      assert.equal(await page.locator("#choose").isVisible(), false);
      stage = "thumbnail inspection and removal";
      await page.getByRole("button", { name: "View photo 2" }).click();
      assert.equal(await page.locator("#position").textContent(), "4 of 4 photos");
      assert.equal(await page.locator("#preview").getAttribute("alt"), "Photo 2 of 4 selected");
      assert.equal(await page.locator("#photos button[aria-pressed=true]").getAttribute("aria-label"), "View photo 2");
      await page.getByRole("button", { name: "View photo 4" }).click();
      await page.locator("#remove").click();
      assert.equal(await page.locator("#position").textContent(), "3 of 4 photos");
      assert.equal(await page.locator("#preview").getAttribute("alt"), "Photo 3 of 3 selected");
      assert.equal(await page.locator("#more").isVisible(), true);
      assert.equal(await page.locator("#send-label").textContent(), "Send 3 photos to computer");
      await page.evaluate(() => Promise.all([...document.images].map(image => image.decode())));
      assert.equal(await page.locator("#photos img").evaluateAll(images =>
        images.every(image => image.width > 40 && image.height > 40 && image.height < 120)), true);
      if (process.env.LAYERWORK_PHONE_REVIEW) {
        await page.screenshot({ path: process.env.LAYERWORK_PHONE_REVIEW, fullPage: true });
      }
    } else {
      assert.equal(await page.locator("#take").isVisible(), false);
      await page.locator("#remove").click();
      assert.equal(await page.locator("#send").isVisible(), false);
      stage = "portrait phone photo";
      const portrait = await page.evaluate(async () => {
        const canvas = document.createElement("canvas");
        canvas.width = 270;
        canvas.height = 600;
        const blob = await new Promise(resolve => canvas.toBlob(resolve));
        return Array.from(new Uint8Array(await blob.arrayBuffer()));
      });
      await select("#choose", {
        name: "portrait.png", mimeType: "image/png", buffer: Buffer.from(portrait)
      }, 1);
      await page.evaluate(() => Promise.all([...document.images].map(image => image.decode())));
      assert.equal(await page.locator("#preview").evaluate(image =>
        image.naturalWidth === 270 && image.naturalHeight === 600 && getComputedStyle(image).objectFit === "contain"), true);
      assert.equal(await page.locator("#photos img").evaluate(image => image.height < 120), true);
    }
    for (const width of [320, 390]) {
      await page.setViewportSize({width, height: 780});
      assert.equal(await page.evaluate(() => document.body.scrollWidth <= window.innerWidth), true);
    }
    stage = "before send";
    assert.deepEqual(captures, [["GET", "127.0.0.1"]]);
    stage = "send";
    await page.locator("#send").click();
    const heading = slots === 1 ? "Photo transferred" : slots === 4 ? "3 photos transferred" : "8 photos transferred";
    await page.getByRole("heading", { name: heading }).waitFor();
    stage = "after send";
    assert.deepEqual(captures, [["GET", "127.0.0.1"], ["POST", "127.0.0.1"]]);
    assert.equal(await page.locator("#preview").isVisible(), false);
    assert.equal(await page.locator("#preview").getAttribute("src"), null);
    assert.equal(await page.locator("#photos button").count(), 0);
    assert.equal(await page.locator("#complete").isVisible(), true);
    assert.equal(await page.locator("#controls").isVisible(), false);
    if (slots === 4 && process.env.LAYERWORK_PHONE_COMPLETE) {
      await page.screenshot({ path: process.env.LAYERWORK_PHONE_COMPLETE });
    }
  } finally {
    await browser.close();
  }
}

test().catch(() => {
  console.error("Phone browser check failed during " + stage + ".");
  process.exitCode = 1;
});

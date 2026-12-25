(() => {
  "use strict";
  const byId = (id) => document.getElementById(id);
  const preview = byId("preview");
  const controls = byId("controls");
  const message = byId("message");
  const send = byId("send");
  const take = byId("take");
  const camera = byId("camera");
  const library = byId("library");

  function status(text, error = false) {
    message.classList.toggle("error", error);
    message.textContent = text;
  }

  function busy(active) {
    for (const button of controls.querySelectorAll("button")) button.disabled = active;
  }

  function finish(title, hint) {
    controls.hidden = true;
    byId("frame").hidden = true;
    byId("privacy").hidden = true;
    preview.width = 0;
    status("");
    byId("title").textContent = title;
    byId("hint").textContent = hint;
    byId("title").focus();
  }

  // The fragment comes from the QR code. It never goes in an HTTP request.
  const fragment = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  if (!/^[A-Za-z0-9_-]{43}$/.test(fragment) || !window.phoneCipher || !window.crypto?.getRandomValues) {
    finish("Scan the code again", "Open the full QR link in your phone’s browser to send a photo.");
    return;
  }
  const key = Uint8Array.from(atob(fragment.replace(/-/g, "+").replace(/_/g, "/") + "="),
    (c) => c.charCodeAt(0));

  async function select(input) {
    const file = input.files[0];
    if (!file) return;
    input.value = "";
    busy(true);
    status("Preparing your preview…");
    const image = new Image();
    const url = URL.createObjectURL(file);
    try {
      if (file.size > 64 * 1024 * 1024) throw new Error();
      image.src = url;
      await image.decode();
      // Draw upright pixels on white. The original, file name and camera
      // metadata never leave the browser.
      const scale = Math.min(1, 2048 / Math.max(image.naturalWidth, image.naturalHeight));
      preview.width = Math.max(1, Math.round(image.naturalWidth * scale));
      preview.height = Math.max(1, Math.round(image.naturalHeight * scale));
      const context = preview.getContext("2d");
      context.fillStyle = "white";
      context.fillRect(0, 0, preview.width, preview.height);
      context.drawImage(image, 0, 0, preview.width, preview.height);
      byId("guide").setAttribute("hidden", "");
      preview.hidden = false;
      byId("title").textContent = "Check your photo";
      byId("hint").textContent = "Check the details and the background. You can crop the photo in Layerwork.";
      byId("take-label").textContent = "Retake photo";
      take.classList.remove("primary");
      send.hidden = false;
      status("");
    } catch {
      status("Couldn’t open that photo. Try a smaller JPEG or take a new photo.", true);
    } finally {
      URL.revokeObjectURL(url);
      busy(false);
    }
  }

  async function upload() {
    busy(true);
    status("Sending your photo…");
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 40000);
    try {
      const jpeg = await new Promise(resolve => preview.toBlob(resolve, "image/jpeg", 0.92));
      if (!jpeg || jpeg.type !== "image/jpeg" || jpeg.size > 8 * 1024 * 1024) {
        status("Couldn’t prepare this image. Choose a smaller photo.", true);
        return;
      }
      const nonce = crypto.getRandomValues(new Uint8Array(12));
      const bytes = new Uint8Array(await jpeg.arrayBuffer());
      const encrypted = phoneCipher.chacha20poly1305(key, nonce).encrypt(bytes);
      const response = await fetch(location.pathname, {
        method: "POST", credentials: "omit", redirect: "error", signal: controller.signal,
        body: new Blob([nonce, encrypted], { type: "application/octet-stream" })
      });
      if (response.status === 204) {
        key.fill(0);
        finish("Photo sent", "Review the photo in Layerwork on your computer. You can close this tab.");
      } else if (response.status === 422 || response.status === 413) {
        status("Layerwork couldn’t accept this photo. Check your attachment limits or choose a smaller photo.", true);
      } else if (response.status === 409) {
        status("Another photo is arriving. Check Layerwork before trying again.", true);
      } else {
        finish("Start a new transfer", "Choose Use phone camera in Layerwork and scan the new code.");
      }
    } catch {
      status("Couldn’t confirm delivery. Check Layerwork and your Wi-Fi. If the code expired, scan a new one.", true);
    } finally {
      clearTimeout(timer);
      busy(false);
    }
  }

  take.onclick = () => camera.click();
  byId("choose").onclick = () => library.click();
  camera.onchange = () => select(camera);
  library.onchange = () => select(library);
  send.onclick = upload;
  controls.hidden = false;
})();

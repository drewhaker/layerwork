(() => {
  "use strict";
  const byId = (id) => document.getElementById(id);
  const main = document.querySelector("main");
  const limit = Number(main.dataset.slots);
  const forLabel = main.dataset.purpose === "label";
  byId("purpose").textContent = forLabel ? "Filament label scan" : "Design assistant";
  byId("capacity").textContent = limit === 1
    ? "Transfer one photo directly to your computer."
    : `Transfer up to ${limit} photos directly to your computer.`;
  const preview = byId("preview");
  const controls = byId("controls");
  const message = byId("message");
  const send = byId("send");
  const take = byId("take");
  const camera = byId("camera");
  const library = byId("library");
  const strip = byId("photos");
  const review = byId("review");
  const choose = byId("choose");
  const more = byId("more");
  const sources = byId("sources");
  const maxBytes = 8 * 1024 * 1024;
  let photos = [];
  let current = 0;
  let retaking = false;

  function status(text, error = false) {
    message.classList.toggle("error", error);
    message.textContent = text;
  }

  function busy(active) {
    for (const button of main.querySelectorAll("button")) button.disabled = active;
  }

  function finish(title, hint, transferred = false) {
    byId("complete").classList.toggle("multiple", photos.length > 1);
    controls.hidden = true;
    byId("frame").hidden = true;
    byId("privacy").hidden = true;
    review.hidden = true;
    preview.removeAttribute("src");
    strip.replaceChildren();
    for (const p of photos) URL.revokeObjectURL(p.url);
    photos = [];
    status("");
    main.classList.remove("reviewing");
    main.classList.toggle("transferred", transferred);
    byId("check").toggleAttribute("hidden", !transferred);
    byId("complete").hidden = !transferred;
    byId("title").textContent = title;
    byId("hint").hidden = false;
    byId("hint").textContent = hint;
    byId("title").focus();
  }

  // The fragment comes from the QR code. It never goes in an HTTP request.
  const fragment = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  if (!/^[A-Za-z0-9_-]{43}$/.test(fragment) || !window.phoneCipher || !window.crypto?.getRandomValues) {
    finish("Scan the code again", "Open the full QR link in your phone’s browser to send photos.");
    return;
  }
  const key = Uint8Array.from(atob(fragment.replace(/-/g, "+").replace(/_/g, "/") + "="),
    (c) => c.charCodeAt(0));

  function inspect(index) {
    current = index;
    preview.src = photos[index].url;
    preview.alt = `Photo ${index + 1} of ${photos.length} selected`;
    for (const [i, button] of Array.from(strip.children).entries()) {
      button.setAttribute("aria-pressed", String(i === index));
    }
    const thumb = strip.children[index];
    strip.scrollLeft += thumb.getBoundingClientRect().left - strip.getBoundingClientRect().left
      - (strip.clientWidth - thumb.clientWidth) / 2;
  }

  function showSources(visible) {
    sources.hidden = !visible;
    more.setAttribute("aria-expanded", String(visible));
    byId("more-label").textContent = visible ? "Cancel" : "Add more";
  }

  function show(blobs, index) {
    const count = blobs.length;
    const empty = count === 0;
    const previous = photos;
    photos = blobs.map(blob => ({ blob, url: URL.createObjectURL(blob) }));
    main.classList.toggle("reviewing", !empty);
    review.hidden = preview.hidden = send.hidden = empty;
    byId("guide").toggleAttribute("hidden", !empty);
    more.hidden = empty || count >= limit;
    showSources(empty);
    byId("position").textContent = limit === 1 ? "1 photo" : `${count} of ${limit} photos`;
    take.classList.toggle("primary", empty);
    byId("take-label").textContent = empty ? "Take photo" : "Take another photo";
    byId("title").textContent = empty ? "Add photos" : "Review photos";
    byId("hint").hidden = !empty;
    byId("hint").textContent = forLabel ? "Keep the label in focus." : "Keep the whole part in focus.";
    byId("send-label").textContent = count === 1 ? "Send photo to computer" : `Send ${count} photos to computer`;
    strip.replaceChildren();
    photos.forEach((photo, i) => {
      const thumb = document.createElement("button");
      const image = document.createElement("img");
      image.src = photo.url;
      image.alt = "";
      thumb.setAttribute("aria-label", `View photo ${i + 1}`);
      thumb.append(image);
      thumb.onclick = () => inspect(i);
      strip.append(thumb);
    });
    if (empty) preview.removeAttribute("src");
    else inspect(Math.min(index, count - 1));
    for (const p of previous) URL.revokeObjectURL(p.url);
  }

  // Render one upright photo at a time on white. Only JPEG pixels enter the
  // preview queue. Camera metadata and the original files stay on the phone.
  async function render(file, edge, quality) {
    if (file.size > 64 * 1024 * 1024) throw new Error();
    const image = new Image();
    const url = URL.createObjectURL(file);
    const canvas = document.createElement("canvas");
    try {
      image.src = url;
      await image.decode();
      const scale = Math.min(1, edge / Math.max(image.naturalWidth, image.naturalHeight));
      canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
      canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
      const ctx = canvas.getContext("2d");
      ctx.fillStyle = "white";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
      const jpeg = await new Promise(resolve => canvas.toBlob(resolve, "image/jpeg", quality));
      if (jpeg?.type !== "image/jpeg") throw new Error();
      return jpeg;
    } finally {
      canvas.width = 0;
      URL.revokeObjectURL(url);
    }
  }

  // Only shrink large photos when the whole upload would exceed 8 MiB.
  // Rebuild the previews before Send so they show the exact bytes to be sent.
  async function fit(blobs) {
    const available = maxBytes - (blobs.length === 1 ? 0 : 4 + 4 * blobs.length);
    const size = () => blobs.reduce((sum, blob) => sum + blob.size, 0);
    if (size() <= available) return false;
    for (const [edge, quality] of [[1536, 0.85], [1024, 0.8], [768, 0.75]]) {
      for (let i = 0; i < blobs.length; i++) {
        if (blobs[i].size > available / blobs.length) blobs[i] = await render(blobs[i], edge, quality);
      }
      if (size() <= available) return true;
    }
    throw new Error();
  }

  async function select(input, replace) {
    const files = Array.from(input.files);
    if (!files.length) return;
    input.value = "";
    if (files.length > (replace ? 1 : limit - photos.length)) {
      status(`Choose fewer photos. This transfer can include up to ${limit}.`, true);
      return;
    }
    busy(true);
    const blobs = photos.map(p => p.blob);
    try {
      for (const [index, file] of files.entries()) {
        status(`Preparing photo ${index + 1} of ${files.length}…`);
        const jpeg = await render(file, 2048, 0.92);
        if (replace) blobs[current] = jpeg;
        else blobs.push(jpeg);
      }
      const resized = await fit(blobs);
      show(blobs, replace ? current : blobs.length - 1);
      status(resized ? "Resized large photos to fit. Check the details before sending." : "");
    } catch {
      status("Couldn’t add these photos. Try a smaller JPEG or take a new photo.", true);
    } finally {
      busy(false);
    }
  }

  function selection() {
    if (photos.length === 1) return photos[0].blob;
    // LP v1. The count, lengths and JPEGs share one authenticated envelope.
    const parts = [new Uint8Array([0x4c, 0x50, 1, photos.length])];
    for (const { blob } of photos) {
      const length = new DataView(new ArrayBuffer(4));
      length.setUint32(0, blob.size);
      parts.push(length, blob);
    }
    return new Blob(parts);
  }

  async function upload() {
    busy(true);
    const single = photos.length === 1;
    status(single ? "Sending your photo…" : `Sending ${photos.length} photos…`);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 40000);
    try {
      const nonce = crypto.getRandomValues(new Uint8Array(12));
      const bytes = new Uint8Array(await selection().arrayBuffer());
      const encrypted = phoneCipher.chacha20poly1305(key, nonce).encrypt(bytes);
      const response = await fetch(location.pathname, {
        method: "POST", credentials: "omit", redirect: "error", signal: controller.signal,
        body: new Blob([nonce, encrypted], { type: "application/octet-stream" })
      });
      if (response.status === 204) {
        key.fill(0);
        finish(single ? "Photo transferred" : `${photos.length} photos transferred`,
          `Review ${single ? "it" : "them"} on your computer before sending to ChatGPT.`, true);
      } else if (response.status === 422 || response.status === 413) {
        status("Layerwork couldn’t accept this selection. Remove a photo or choose a smaller one.", true);
      } else if (response.status === 409) {
        status("Another transfer is in progress. Check Layerwork before trying again.", true);
      } else {
        key.fill(0);
        finish("Start a new transfer", "Choose Phone camera in Layerwork and scan the new code.");
      }
    } catch {
      status("Couldn’t confirm delivery. Check Layerwork and your Wi-Fi. If the code expired, scan a new one.", true);
    } finally {
      clearTimeout(timer);
      busy(false);
    }
  }

  more.onclick = () => showSources(sources.hidden);
  take.onclick = () => { retaking = false; camera.click(); };
  byId("retake").onclick = () => { retaking = true; camera.click(); };
  byId("remove").onclick = () => {
    const blobs = photos.map(p => p.blob);
    blobs.splice(current, 1);
    show(blobs, current);
    status("");
  };
  choose.onclick = () => library.click();
  camera.onchange = () => select(camera, retaking);
  library.onchange = () => select(library, false);
  send.onclick = upload;
  show([], 0);
  controls.hidden = false;
})();

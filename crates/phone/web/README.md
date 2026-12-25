# Phone capture page

Layerwork embeds this page and its dependencies in the executable. Normal
builds and transfers need neither Node nor a separate web server. Camera
capture uses the mobile file picker. The library picker is a fallback.

The QR link carries an unpredictable path and a separate 32-byte key in its
URL fragment. The page removes the fragment from the current history entry
and uses the key locally. Each POST to the original path contains a fresh
12-byte nonce followed by the ChaCha20-Poly1305 ciphertext and 16-byte tag.
The receiver authenticates the body before handing the JPEG to the desktop
decoder. The encryption protects against passive observation. A local HTTP
page cannot authenticate its own source against active modification. See
the [trusted network requirement](../../../docs/media.md#take-a-photo-with-a-phone).

## Rebuild the browser dependency

`chacha20poly1305.min.js` contains the browser implementation from
[@noble/ciphers 2.5.0](https://www.npmjs.com/package/@noble/ciphers/v/2.5.0)
and its MIT license. To reproduce it from this directory with Node 22 and npm,
run the following in a shell.

```sh
set -eu
out="$PWD/chacha20poly1305.min.js"
work=$(mktemp -d)
(
  cd "$work"
  npm install --ignore-scripts --no-save --no-fund --no-audit @noble/ciphers@2.5.0 esbuild@0.27.4
  {
    echo '/*! @noble/ciphers 2.5.0, ChaCha20-Poly1305. See web/README.md.'
    cat node_modules/@noble/ciphers/LICENSE
    echo ' */'
    echo 'export {chacha20poly1305} from "@noble/ciphers/chacha.js";' |
      node_modules/.bin/esbuild --bundle --target=es2020 --minify --format=iife --global-name=phoneCipher
  } > bundle.js
  cmp bundle.js "$out"
)
```

For a browser check, select **Use phone camera**, scan the QR code, and
try both photo pickers. Check that a retake replaces the preview and that
only **Send photo to Layerwork** uploads an image. The desktop should show
one attached still ready to crop. The original link should stop working after success,
dismissal, or expiry. Keep live QR codes out of logs and screenshots.

## Automated mobile browser check

From the repository root, use Node 22 and the following commands. Chromium
runs with an isolated profile, one loopback listener and the application
logo as a synthetic photo. The check exercises both pickers, verifies that
neither selection uploads anything, and delivers one JPEG on Send.
Set `LAYERWORK_PHONE_PREVIEW` to a PNG path to capture the blank mobile picker.

```sh
(
  set -eu
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  npm install --prefix "$work" --ignore-scripts --no-audit --no-fund playwright-core@1.58.2
  "$work/node_modules/.bin/playwright-core" install chromium --only-shell
  NODE_PATH="$work/node_modules" cargo test --locked -p layerwork-phone browser_sends_one_jpeg_over_loopback -- --ignored
)
```

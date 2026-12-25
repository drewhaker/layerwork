# ChatGPT in Layerwork

**Live sign-in and inference are pending verification.** The native adapter has passed tests against a local provider and a disposable Ubuntu keyring. We have yet to verify sign-in, model availability and a completed request with a real ChatGPT account. You can keep designing, saving and exporting offline.

Layerwork uses [OpenAI’s sign-in flow for locally hosted and open-source apps](https://developers.openai.com/siwc/token-sharing-open-source). A paid or remotely hosted distribution needs separate review. Model access depends on the account, workspace, permissions and remaining usage. Eligible requests can consume your ChatGPT plan or credits. Layerwork has no API key or alternate billing path.

## Explore the Assistant offline

Press **Alt+3** in an open project. Select **Review context** to choose which parts, photos and material settings to include. Use the arrow beside the prompt or **Review request** to inspect the outgoing message. Only **Send to ChatGPT** sends it after you approve the request.

For an offline edit, open **Projects → Spice rack sample**, select Pin 3 and choose **Try two looser and two tighter pins** in the Assistant. Inspect the proposed shank diameters, then choose **Discard** to leave your project unchanged. To try history tools, select a past checkpoint and open the Assistant in **History** mode. You can [review a proposed branch and tag](evidence/assistant-history.png) before creating them. Use distinct names for the two. Select **Back to latest** to resume work.

## Try it on Ubuntu 24.04

Use a graphical session with a default browser and an unlocked Secret Service keyring. For a source build on a standard GNOME desktop, install the integration dependencies with the following command.

```sh
sudo apt install ca-certificates libglib2.0-bin libsecret-tools gnome-keyring
```

1. Choose **Settings → Manage account** or **Assistant → Connect ChatGPT**, then **Continue with ChatGPT**. Check the browser is on `auth.openai.com`. Choose the account and workspace you want to register with Layerwork. Review the permissions before accepting. You can cancel or decline.
2. Return to Layerwork. Identity-only permission leaves plan usage disabled. To enable it later, select the same saved account and continue again. Choose a new registration for another account or workspace.
3. Choose a model from the selected account. Use [Manage usage](https://chatgpt.com/settings/usage) to check your limits. For an optional live test, start a disposable project and ask for a simple cube. Review the text and included context before sending. Skip sensitive projects.
4. Inspect the proposed changes. Reject the first proposal and verify that the design is unchanged. A second request may consume more usage. Apply only a result you have reviewed and compare the new draft with its starting revision.
5. Sign out and reopen Layerwork. The account label should remain available for later sign-in. If remote revocation could not be confirmed, disconnect the app in ChatGPT settings as well. [Sessions and revocation](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)

## After an upgrade

The first time you open **Settings**, **Assistant** or the label scanner, Layerwork checks your local keyring for the last selected account. A single registration from an older release resumes automatically if its session is still usable. For multiple older registrations, open **Settings → Manage account** and choose **Use** beside the account you want. If the keyring was locked, unlock it and choose **Saved accounts** to retry.

Choose **Load models** to pick or change the model for this account. Layerwork remembers each account’s choice and checks availability before sending a request. Restoring a session makes no network request and grants no approval to send anything. If the model is unavailable, choose another one. If the session has expired and cannot refresh, use **Sign in again**. Signing out leaves the registration available and keeps the app signed out on restart.

## Weekly usage

Choose **Assistant → Check via Codex** above the prompt, or **Settings → Weekly usage → Check via Codex**. The meter shows how much of the ChatGPT account’s **Codex weekly allowance** is used and left, when it resets if reported, and how recently the figure was checked. The percentage used stays above the message field as you scroll the conversation. Click the reading for the remaining allowance, reset time and controls. Other product and model limits can differ. Open [Manage usage](https://chatgpt.com/settings/usage) for account details.

- This optional check requires the [Codex CLI](https://developers.openai.com/codex/cli/) signed in with ChatGPT. Layerwork looks in `~/.local/bin/codex` and then your desktop session’s `PATH`. The Debian package does not install Codex. If it only works in your terminal, try starting `layerwork` from that terminal.
- The [Codex app server](https://learn.chatgpt.com/docs/app-server) reads its own signed-in account and current limits. Layerwork sends only initialization, `account/read` and `account/rateLimits/read` over standard input. The CLI may contact OpenAI for current data. No conversation starts, and Layerwork receives no CLI credentials. This check works without a separate Layerwork sign-in. If a Layerwork account is active, its email must match. The CLI is never used to send design requests.
- **Refresh** updates the reading. While enabled, Layerwork checks every five minutes while the assistant pane is open. **Stop**, changing accounts and closing the application clear the reading and end automatic checks. A reset, an hour-old reading or an unsuccessful check clears the previous percentage. A completed ChatGPT response can also populate the meter if it supplies weekly limit metadata.
- Only an explicit seven-day window for the default Codex limit qualifies. Short or model-specific windows, token counts and missing data never become an estimated percentage. The reading and masked account hint stay out of saved projects and backups.

The [Assistant](evidence/assistant-history.png) and [account review](evidence/assistant-approval.png) screenshots use a simulated reading of 37% used. An independent read-only check using the installed Codex CLI 0.180.0 returned a current seven-day window. To repeat it with your own signed-in CLI, run `cargo test --locked -p layerwork-chatgpt live_weekly_usage -- --ignored --nocapture`. This opt-in check prints neither your account nor your percentage.

## Ask for a color change

1. In **Filaments → Inventory**, mark the spools on hand as in stock. In **Models**, select an existing part.
2. In **Assistant → Review context → Model**, enable **Share filament colors for recoloring or color bands**. You can filter by profile name or hex value to limit the choices. This option is also available under **From photo**.
3. Ask for one color, or give a direction, distance and color for each band. On the sample pencil cup, try “Make the top 22 mm Honey and the rest Cobalt.” Ask for any other edits to this part separately.
4. Choose **Review request**. Verify the selected parts and shared swatches. The request includes the available profile names, revision IDs, hex colors and current color arrangement. Spool labels and lot fields stay local. Avoid personal information in profile names and inspect **Exact text and context** before sending.
5. After a reply, check the proposed colors in the 3D preview. The proposal replaces the existing colors or inlay. Use **Apply preview** to save it to the draft or **Discard** to leave the part as it was. Save a checkpoint to keep this version.

Color sharing starts off. A reply can use only the offered revisions on approved parts. A spool must still be available when you apply the change. A part can have two to four bands along a printer axis. Offsets are measured from the part’s lowest coordinate along that axis. A cut through a flat ledge or a mesh with gaps can fail. Move the cut or try another axis.

[Choose the shared context](evidence/assistant-context.png) · [Review four shared colors and the outgoing request](evidence/assistant-approval.png)

## What leaves the computer

The provider sends system instructions, the reviewed prompt and context, and approved stills for that request. The adapter accepts up to 128 KiB of combined text and up to eight JPEG, PNG or WebP images totaling at most 16 MiB. Choose a model that accepts image input. For video, select and review individual frames. The provider receives no video, audio, file paths, secret store access or executable tools. [OpenAI’s current input and tool limits](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

The adapter lists models for the active account, checks the selection again before sending, and uses the [Responses API](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) with `store: false` and `stream: true`. It accepts text only after `response.completed`. Interruptions, incomplete output and quota failures discard partial text. Canceling stops local processing. Any usage already incurred may still count. The adapter never automatically resends an inference request.

## Account protection and recovery

- The [browser sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) uses a new loopback port on `127.0.0.1`, state, nonce and PKCE for every attempt. The callback closes after five minutes. Layerwork checks the published endpoints, signature, issuer, audience, expiration and nonce before accepting the identity. Reauthorization also checks the saved account.
- A local Secret Service record named **Layerwork ChatGPT accounts** stores the installation identifier, registrations, verified identity labels and active sessions. The browser asks you to choose the account again because Layerwork omits the optional ID token hint. Tokens stay out of command arguments, projects, backups and diagnostics. Deleting the keyring entry removes all saved registrations on this installation.
- The adapter serializes requests and [rotates credentials](https://developers.openai.com/siwc/token-sharing-open-source/token-reference) near expiry. A confirmed expired or revoked refresh grant requires signing in to the saved account again. A temporary infrastructure failure leaves the profile in place.
- If the keyring is unavailable, unlock it or start a desktop Secret Service session. For access or quota errors, check the account, workspace, model and limits. If sharing diagnostics, include the status and request ID when available. Keep callback URLs, credentials, project data and images private. [OpenAI’s error guide](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)

## Repeat the offline provider tests

With Rust and `openssl` installed and the locked dependencies cached, run this from the repository root.

```sh
cargo test --locked --offline -p layerwork-chatgpt
```

The tests use an in-memory account store, temporary signing keys and a loopback HTTP server. They cover callback validation, changes in issuer metadata, identity and scope checks, saved-account reuse, token rotation, sign-out, model visibility, approved image requests, cancellation, broken streams and quota loss. They do not open a browser or read your desktop keyring.

The [Ubuntu keyring regression test](testing.md#joint-test-and-upgrades) uses a private D-Bus session and synthetic accounts to exercise the actual GNOME Keyring and `secret-tool` adapter.

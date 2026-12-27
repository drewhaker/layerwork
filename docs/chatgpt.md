# Assistant providers in Layerwork

Open **Settings → AI providers → Manage account**, or use the account icon in **Assistant**. Choose a provider and model. The saved choice applies when you reopen Layerwork. Check the provider above the prompt before sending. Switching providers clears the open conversation and project attachments. A pending request or suggestion must finish first. If you change providers while viewing a design preview, Layerwork discards that preview.

| Provider | How to connect | Model choice |
| --- | --- | --- |
| ChatGPT | Choose **Continue with ChatGPT** and complete browser sign-in. | Load the account’s models. |
| Gemini | Install [Google Antigravity CLI](https://antigravity.google/docs/ide/extensions/acp/) and sign in with `agy acp --login` in a terminal. Google [moved individual Gemini CLI access](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/) to Antigravity. | Pro or Flash tier |
| Claude | Install [Claude Code](https://code.claude.com/docs/en/overview), run `claude` in a terminal, and complete its sign-in. | Sonnet, Opus or Haiku alias |

The optional CLI integrations require recent versions of the official applications on the desktop session’s `PATH` or in `~/.local/bin`. On Windows, use the native executables. The **Using** path identifies the program Layerwork found. Check the path in **Manage account** and verify your CLI account, available models, settings, hooks and billing before sending. Model access depends on your plan. Only ChatGPT provides a weekly usage meter here. If you change an account outside Layerwork, choose **Clear conversation** before the next request.

Each send starts a new CLI process in a temporary folder. The project stays in Layerwork. The CLI gets the [request context](#what-leaves-the-computer) and inline photos through standard input. Layerwork asks for an answer with no agent tools, rejects tool requests and checks proposed edits locally. **Cancel** stops the local request. A CLI timeout, unsupported photo, missing sign-in or invalid response leaves the draft unchanged. There is no automatic fallback to another provider.

The installed CLIs own authentication and may keep their own session records. Their global customizations, service policies and charges can apply. Layerwork saves the selected provider and model alias locally, never reads the CLI login tokens and does not pass API key environment variables from your terminal. Sign out using the relevant CLI. See [Google’s ACP integration](https://antigravity.google/docs/ide/extensions/acp/) and [Anthropic’s rules for Claude Code](https://code.claude.com/docs/en/legal-and-compliance). Offline tests exercise the two protocols with simulated CLI programs. Live account behavior needs verification.

## ChatGPT connection

**Live sign-in and inference are pending verification.** The native adapter has passed tests against a local provider and a disposable Ubuntu keyring. We have yet to verify sign-in, model availability and a completed request with a real ChatGPT account. You can keep designing, saving and exporting offline.

Layerwork uses [OpenAI’s sign-in flow for locally hosted and open-source apps](https://developers.openai.com/siwc/token-sharing-open-source). A paid or remotely hosted distribution needs separate review. Model access depends on the account, workspace, permissions and remaining usage. Eligible requests can consume your ChatGPT plan or credits. Layerwork has no API key or alternate billing path.

## Design and ask questions

Press **Alt+3** in a project. Ask a question, describe an edit or attach a photo with the paperclip. The [photo picker](media.md) shares your draft with Assistant. **Back** returns to the chat with your message and crops intact. Include known measurements and tolerances in the message. **Enter** and the send arrow submit immediately. **Shift+Enter** starts a new line. Check your attachments and [what goes with a message](#what-leaves-the-computer) before sending.

**Try a design request** such as “On a new branch, use the slotted panel on plate 1 to make a snap-in headphone holder on plate 2. The panel is vertical. Print the hook on its side.” Describe your own part and any critical dimensions. The Assistant can use all plates, add a plate, extrude a side profile, join shapes, cut holes, or edit an existing part. A detailed mesh may need a separate mating part. Check clearances and print a test piece before relying on a fit.

- **Review the geometry.** Use the plate menu to inspect each proposed plate. Check fit warnings and **See every change**. Apply the batch as one draft change or discard it. If the request includes a new branch, check the name. Saving the source draft creates a checkpoint with all plates and imports before applying the new geometry on its own branch.
- **Work with history.** Ask to create a branch, open an existing branch, save a checkpoint or add a tag. Each proposed action shows what will happen. From a saved checkpoint you can ask questions or create branches and tags. Return to the latest draft to edit. In a History comparison, **Ask about this comparison** attaches that checkpoint to your next message only.
- **Keep the conversation.** You can look at another plate while a reply is in progress. A suggestion keeps its original target. If you switch branches, return to the original branch to review the proposal or dismiss it. Layerwork checks the design again before showing and applying a proposal. **Clear conversation** forgets the in-memory chat. Changing projects or accounts clears it too.

For an [offline edit](debug-logs.md#try-it-without-signing-in), select an editable pin and choose **Preview five pin sizes** or **Try two looser and two tighter pins**. These local suggestions work without an account.

Try “Merge the taller branch into main” or “Delete the taller branch” with the name of an existing branch. The Assistant opens the [branch review](recovery.md#merge-delete-or-restore-a-branch). You choose the conflict resolutions and confirm the change. A deletion with unmerged work requires typing the name yourself.

## Try it on Ubuntu 24.04

Use a graphical session with a default browser and an unlocked Secret Service keyring. For a source build on a standard GNOME desktop, install the integration dependencies with the following command.

```sh
sudo apt install ca-certificates libglib2.0-bin gnome-keyring
```

1. Choose **Settings → AI providers → Manage account** or **Assistant → Choose provider → ChatGPT**, then **Continue with ChatGPT**. Check the browser is on `auth.openai.com`. Choose the account and workspace you want to register with Layerwork. Review the permissions before accepting. You can cancel or decline.
2. Return to Layerwork. Identity-only permission leaves plan usage disabled. To enable it later, select the same saved account and continue again. Choose a new registration for another account or workspace.
3. Choose a model from the selected account. Use [Manage usage](https://chatgpt.com/settings/usage) to check your limits. For an optional live test, start a disposable project and ask for a simple cube. Check for sensitive information in your project, history and attachments before sending.
4. Inspect the proposed changes. Reject the first proposal and verify that the design is unchanged. A second request may consume more usage. Apply only a result you have reviewed and compare the new draft with its starting revision.
5. Sign out and reopen Layerwork. The account label should remain available for later sign-in. If remote revocation could not be confirmed, disconnect the app in ChatGPT settings as well. [Sessions and revocation](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)

### Reconnect after a keyring error

If 0.7.1 displayed “The Layerwork keyring record is unreadable”, close that version and install 0.7.2 or later. Choose **Settings → AI providers → Manage account → Continue with ChatGPT** and complete sign-in once. Repeat for any other affected accounts. Leave the old entry in place.

Ubuntu’s previous command-line writer could truncate a long record at 8,192 bytes. Layerwork now saves directly through Secret Service and verifies the full record. Intact registrations keep their existing entry. If the original is damaged, the new login uses **Layerwork ChatGPT accounts (reconnected)**. The missing parts cannot be restored. Never paste a keyring entry or browser callback into a support message.

## After an upgrade

The first time you open **Settings**, **Assistant** or the label scanner, Layerwork checks your local keyring for the last selected account. A single registration from an older release resumes automatically if its session is still usable. For multiple older registrations, open **Settings → AI providers → Manage account** and choose **Use** beside the account you want. If the keyring was locked, unlock it and choose **Saved accounts** to retry.

Choose **Load models** to pick or change the model for this account. Layerwork remembers each account’s choice and checks availability before sending a request. Restoring a session works locally. Press Send or Enter when you are ready to share a message. If the model is unavailable, choose another one. If the session has expired and cannot refresh, use **Sign in again**. Signing out leaves the registration available and keeps the app signed out on restart.

## Weekly usage

Choose **Assistant → Check via Codex** above the prompt, or **Settings → Weekly usage → Check via Codex**. The meter shows how much of the ChatGPT account’s **Codex weekly allowance** is used and left, when it resets if reported, and how recently the figure was checked. The percentage used stays above the message field as you scroll the conversation. Click the reading for the remaining allowance, reset time and controls. Other product and model limits can differ. Open [Manage usage](https://chatgpt.com/settings/usage) for account details.

- This optional check requires the [Codex CLI](https://developers.openai.com/codex/cli/) signed in with ChatGPT. Layerwork looks in `~/.local/bin/codex` and then your desktop session’s `PATH`. The Debian package does not install Codex. If it only works in your terminal, try starting `layerwork` from that terminal.
- The [Codex app server](https://learn.chatgpt.com/docs/app-server) reads its own signed-in account and current limits. Layerwork sends only initialization, `account/read` and `account/rateLimits/read` over standard input. The CLI may contact OpenAI for current data. No conversation starts, and Layerwork receives no CLI credentials. This check works without a separate Layerwork sign-in. If a Layerwork account is active, its email must match. The CLI is never used to send design requests.
- **Refresh** updates the reading. While enabled, Layerwork checks every five minutes while the assistant pane is open. **Stop**, changing accounts and closing the application clear the reading and end automatic checks. A reset, an hour-old reading or an unsuccessful check clears the previous percentage. A completed ChatGPT response can also populate the meter if it supplies weekly limit metadata.
- Only an explicit seven-day window for the default Codex limit qualifies. Short or model-specific windows, token counts and missing data never become an estimated percentage. The reading and masked account hint stay out of saved projects and backups.

The [earlier Assistant example](evidence/assistant-history.png) uses a simulated reading of 37% used. To check an installed, signed-in Codex CLI, run `cargo test --locked -p layerwork-chatgpt live_weekly_usage -- --ignored --nocapture`. This opt-in check prints neither your account nor your percentage.

## Copy existing geometry between plates

Name the source part, destination plate and the part you want to keep. For example, “Copy the clamp from plate 3 to plate 2 at its current scale. Keep the bottom 6.8 mm of the copy. Replace the nine separate feet on the holder with that base at the same centers, spaced 28 mm apart. Join them to the holder.” Give the first center, orientation and mounting height if the old locations are unclear.

Layerwork copies the local geometry, placement, filament and source information. Splitting caps the cut. A join keeps the target and consumes the other part. Both must be closed, single-color solids with the same material and some shared volume. Touching faces alone are insufficient. Use a measured cut or split if the old feet are already part of the holder.

One pattern can join up to 16 positions. The result is a single mesh. To adjust the pattern, undo the proposal or return to an earlier checkpoint. Check the split, offsets and fit in the preview before applying the change. A rejected join leaves the draft untouched.

## Ask for a color change

1. In **Filaments**, check that the spools you want to use appear on your shelf. Use **Inventory → Restore spool** if needed. In **Models**, select an existing part.
2. Open **Assistant**. Layerwork includes your available colors and current assignments automatically.
3. Ask for one color, or give a direction, distance and color for each band. For a tall part, try “Make the top 10 mm red and the rest blue.” Use color names from your own shelf. Ask for any other edits to this part separately.
4. Press **Enter**. The message includes available profile names, revision IDs, hex colors and the current color arrangement. Spool labels and lot fields stay local. Avoid personal information in profile names.
5. After a reply, check the proposed colors in the 3D preview. The proposal replaces the existing colors or inlay. Use **Apply preview** to save it to the draft or **Discard** to leave the part as it was. Save a checkpoint to keep this version.

A proposed edit can use only compatible revisions and parts in the request or created in the same proposal. A spool must still be available when you apply the change. A part can have two to four bands along a printer axis. Offsets are measured from the part’s lowest coordinate along that axis. A cut through a flat ledge or a mesh with gaps can fail. Move the cut or try another axis.

[Review the included project details](#what-leaves-the-computer)

## If a message did not change the design

By default, conversation text lasts only for the open Assistant session. Before closing the app or changing projects, select the relevant text in the chat bubbles and copy it. On Ubuntu use **Ctrl+C**. The project library, saved checkpoints and backups do not contain a transcript.

To diagnose a new exchange, open [**Settings → Diagnostics → Debug logs**](debug-logs.md) before sending. While logging is on, Layerwork stores new messages and replies in plain text on this computer. Turn logging off after reproducing the issue. In **Chats**, open **Steps** to follow the submission, response, interpretation, proposed changes and review outcome. **Copy this chat** copies just that exchange and its steps. Review private details before sharing any text. **Clear conversation** and **Clear logs** are separate actions.

**Send** submits a request immediately. A reply can be an explanation, a question or a proposed edit. In the last case, check the preview before choosing **Apply preview**. For a suggestion with **Review changes**, open it and check the action before accepting. Save a checkpoint to keep an applied edit in the project history.

For a part change, return to the latest draft. Identify the part and plate, say what you want to build, and give critical measurements in millimeters or choose colors from your available stock. If the reply only described an approach, follow up with “Make a preview using those dimensions.” Check **Chats → Steps** for a rejected operation or a change awaiting review.

## What leaves the computer

Each project request includes your prompt, recent completed chat turns, the displayed design across all plates, part names, dimensions and positions, selected part, fit, print and material settings, color assignments, branch and checkpoint history, relevant test results and notes, and every attached still. For complex parts the request can also include sampled intersections with the surface. These measurements help estimate gaps and walls. Their location and accuracy depend on the model. The current project also includes available filaments and confirmed trays. A historical view uses the selected saved design and its ancestry, alongside the same conversation. Choose **Clear conversation** first if chat about newer work should stay out of the request. The standalone scanner under **Filaments** sends just its label prompt, images and request identifiers.

The adapter accepts up to 128 KiB of combined instructions and text and up to eight images totaling at most 16 MiB. Large projects can have shorter lists and fewer previous messages. The active selection takes priority, and suggested edits are restricted to the parts and compatible colors provided. Choose a model that accepts images. Only selected frames and visible crops are attached. Layerwork excludes source files, raw video, audio, credentials, spool labels and lot numbers. Check names and notes for private information before sending. [Provider input limits](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

The ChatGPT adapter lists models for the active account, checks the selection again before sending, and uses the [Responses API](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) with `store: false` and `stream: true`. It accepts text only after `response.completed`. Interruptions, incomplete output and quota failures discard partial text. Canceling stops local processing. Any usage already incurred may still count. The adapter never automatically resends an inference request.

ChatGPT photo requests use [JSON mode](https://developers.openai.com/api/docs/guides/structured-outputs#json-mode) for one reply covering all the attached views. Layerwork separates [progress messages from the final answer](https://developers.openai.com/api/docs/guides/reasoning#phase-parameter). It checks the request and source identifiers, fields and permitted actions before offering a review. [Troubleshoot a photo reply](media.md#if-layerwork-cant-read-a-photo-reply)

## Account protection and recovery

- The [browser sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) uses a new loopback port on `127.0.0.1`, state, nonce and PKCE for every attempt. The callback closes after five minutes. Layerwork checks the published endpoints, signature, issuer, audience, expiration and nonce before accepting the identity. Reauthorization also checks the saved account.
- Layerwork keeps the installation identifier, registrations, verified identity labels and active sessions on this computer. The browser asks you to choose the account again because Layerwork omits the optional ID token hint. Tokens stay out of command arguments, projects, Layerwork backups and diagnostics.
- **Ubuntu** uses the Secret Service record **Layerwork ChatGPT accounts**. If a damaged record has been detected, follow the [reconnection steps](#reconnect-after-a-keyring-error). Leave existing keyring entries in place.
- **Windows** protects `%LOCALAPPDATA%\Layerwork\ChatGPT\accounts.v1` with the current user's Data Protection API. **macOS** keeps the encryption key in the default Keychain under **Layerwork ChatGPT accounts** and the encrypted file in `~/Library/Application Support/Layerwork/ChatGPT/accounts.v1`. Both builds are experimental. Sign in separately on a new computer and keep account files private.
- The adapter serializes requests and [rotates credentials](https://developers.openai.com/siwc/token-sharing-open-source/token-reference) near expiry. A confirmed expired or revoked refresh grant requires signing in to the saved account again. A temporary infrastructure failure leaves the profile in place.
- For storage errors, unlock the desktop keyring on Linux or macOS and check that your local profile is writable. For access or quota errors, check the account, workspace, model and limits. If sharing diagnostics, include the status and request ID when available. Keep callback URLs, credentials, project data and images private. [OpenAI’s error guide](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)

## Repeat the offline provider tests

With Rust and `openssl` installed and the locked dependencies cached, run this from the repository root.

```sh
cargo test --locked --offline -p layerwork-chatgpt
cargo test --locked --offline -p layerwork desktop::assist::provider
cargo test --locked --offline -p layerwork desktop::workflow::providers
```

The tests use an in-memory account store, temporary signing keys and a loopback HTTP server. They cover callback validation, changes in issuer metadata, identity and scope checks, saved-account reuse, token rotation, sign-out, model visibility, attached image requests, cancellation, broken streams and quota loss. They do not open a browser or read your desktop keyring.

On Ubuntu 24.04, install `dbus-daemon`, `gnome-keyring` and `libsecret-tools`, then run `./scripts/check-keyring.sh`. It creates a disposable home and D-Bus session. It reads a legacy entry, writes and reopens a synthetic session larger than 24 KiB, signs out and retries with a deliberately truncated entry. The check verifies the original stays intact after reconnection.

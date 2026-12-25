# ChatGPT in Layerwork

**Live verification is pending.** The native adapter has passed tests against a local provider and a disposable Ubuntu keyring. We have yet to verify sign-in, model availability and a completed request with a real ChatGPT account. You can keep designing, saving and exporting offline.

Layerwork uses [OpenAI’s sign-in flow for locally hosted and open-source apps](https://developers.openai.com/siwc/token-sharing-open-source). A paid or remotely hosted distribution needs separate review. Model access depends on the account, workspace, permissions and remaining usage. Eligible requests can consume your ChatGPT plan or credits. Layerwork has no API key or alternate billing path.

## Try it on Ubuntu 24.04

Use a graphical session with a default browser and an unlocked Secret Service keyring. For a source build on a standard GNOME desktop, install the integration dependencies with the following command.

```sh
sudo apt install ca-certificates libglib2.0-bin libsecret-tools gnome-keyring
```

1. Choose **Continue with ChatGPT**. Check the browser is on `auth.openai.com`. Choose the account and workspace you want to register with Layerwork. Review the permissions before accepting. You can cancel or decline.
2. Return to Layerwork. Identity-only permission leaves plan usage disabled. To enable it later, select the same saved account and continue again. Choose a new registration for another account or workspace.
3. Choose a model from the selected account. Use [Manage usage](https://chatgpt.com/settings/usage) to check your limits. For an optional live test, start a disposable project and ask for a simple cube. Review the text and included context before sending. Skip sensitive projects.
4. Inspect the proposed changes. Reject the first proposal and verify that the design is unchanged. A second request may consume more usage. Apply only a result you have reviewed and compare the new draft with its starting revision.
5. Sign out and reopen Layerwork. The account label should remain available for later sign-in. If remote revocation could not be confirmed, disconnect the app in ChatGPT settings as well. [Sessions and revocation](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)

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

An additional isolated Ubuntu 24.04 check ran an empty lookup, read a synthetic signed-in profile, signed it out and reopened the retained registration using GNOME Keyring and `secret-tool`.

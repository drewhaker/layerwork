# Debug logs

Use **Settings → Diagnostics → Debug logs** when an action fails or the Assistant answers without making the change you expected. On Ubuntu and Windows, **Ctrl+Shift+L** opens the same window. On macOS use **Command+Shift+L**. You can open the log over a preview without discarding it.

> [!IMPORTANT]
> Logging is off by default. Turning it on saves **new messages you send and the Assistant’s replies in plain text**, including private details you type or the Assistant mentions. It applies to this desktop profile across projects and restarts. Stop logging when you finish investigating.

## Reproduce an issue

1. Choose **Start logging**, then **Done**. The change takes effect immediately. Check the [notice by the Assistant’s send button](evidence/chat-logging-notice.png) before sending anything private.
2. Repeat the action once. If the issue involves an edit, keep the preview open until you have checked it.
3. Reopen **Debug logs** and choose **Stop logging**. This preserves the entries. An open viewer updates automatically. Choose **Refresh** to check immediately.
4. Select **Problems** to include failed, blocked or canceled actions and their related steps. Use **Chats** for requests with a recorded message. Use **All activity** for local operations and sends that were blocked before submission. Choose **Older** to see earlier entries.
5. Match the short ID on the rows to follow one action across steps. Times are in GMT. The duration is measured from the start of that step.

![One attempt to create a project failed because it had no name. The next attempt succeeded with a new action ID.](evidence/debug-logs.png)

### Try it without signing in

Start logging and create a blank project. In **Part → Create a part**, change **Block** to **Pin**. Keep the 8.9 mm shank, choose **Preview new part → Apply preview**, then press **Alt+3**. Choose [**Try two looser and two tighter pins**](evidence/kiln-assistant.png). This preview runs locally without sending a request.

Choose **Discard**, return to **Debug logs** and stop logging. Under **Chats**, look for **Preview five pin sizes locally**. You should see both messages and your decision. Expand **Steps** to check what happened. If you closed Layerwork while the preview was open, the entry will explain why the change was lost when you reopened the app.

![The local pin question, reply and reason the preview was canceled after closing the window](evidence/debug-offline.png)

### Read a ChatGPT result

Open **Chats**. The newest exchange is at the top. Each entry shows the request type, your message, any reply Layerwork could display and the last recorded outcome. Expand **Steps** to see the sequence of actions and timings.

| What you see | What it means |
| --- | --- |
| **Assistant** | The same chat handles questions, models and project history. A reply can contain text, a preview or an action to review. |
| **The suggested part was not included on the target plate** | The proposal referred to an unknown part or the wrong plate. Select the part and specify its plate in a fresh request. |
| **Blocked** before sending | The reason identifies what prevented submission, such as missing account access, a pending review or a required attachment. The unsent draft is excluded. |
| **ChatGPT response received** | The request returned a response. Check the interpretation step to see whether Layerwork could use it. |
| **Explanation only** | The Assistant returned text without a change to apply. Try specifying the part, dimensions or in-stock filament. |
| **The proposed resize requires an editable box** | The suggested operation cannot resize the selected shape. Select an editable box, or adjust the dimensions in the original editor and [import the mesh again](import.md#bring-in-a-model). |
| **Pattern position 3 · Solid operation exceeds the detail budget** | The third copy exceeded the limit on candidate triangle pairs. Separate the copies or simplify a surface. Raising the memory setting does not change this check. Positions start at 1. |
| **Solid input exceeds the triangle limit** or **Solid result exceeds the triangle limit** | Review [Geometry memory](modeling.md#geometry-memory) under **Settings → Advanced**. The app shows triangle counts in its error message. Sanitized diagnostics retain the reason and any pattern position without the counts, part names or coordinates. |
| **Degenerate triangle** | A mesh face collapsed during validation. Check the last proposed operation in **Steps**. For a cut or join, check the alignment and make sure the solids overlap. The draft stays unchanged when a proposal fails. |
| **Proposed** followed by **Preview ready** | The change is waiting for your decision. Check the preview and choose **Apply preview** or **Discard**. |
| **Apply preview** succeeded | The draft changed. Save a checkpoint to keep that version in project history. |
| **Layerwork closed before the preview was applied** | The preview expired when the window closed. Reopen the project and request the edit again. |

For a Studio problem, look for **3MF saved to export history** before a launch failure. If it appears, you can open the saved file from export history after correcting the Studio location.

## Share only what you choose

- **Copy this chat** in **Chats** copies one exchange with its messages, related steps and outcome. Use this to report one unexpected reply.
- **Copy without chat** copies the matching events, including the action names, results and reasons, without either side of the conversation.
- **Copy with chat** also includes the recorded messages. Both buttons below the list include all matching pages.

If the log changed while you were copying, review the updated entries and copy again. Inspect the clipboard contents before pasting into a report. Layerwork never sends the logs automatically.

The technical entries include the Layerwork version, operating system, times and randomly generated session and action IDs. The logger excludes sign-in records, automatic project context, pairing codes, attachment bytes and raw service responses. Received text is the validated reply shown in the app. For an unrecognized error, the log gives a generic explanation. Note the message on screen while it is visible.

Layerwork masks common credential formats, including pasted private key blocks. Other private text can still appear, so review the messages before sharing. Very long messages are shortened after 80 KiB and marked in the log.

## Retention and removal

Layerwork keeps two files of up to 1 MiB each. Older entries roll off automatically. **Clear logs → Delete logs** removes both files and prevents late replies from bringing back the cleared text. If logging is on, it continues with new actions. A click on a preview that was already open can appear as a new action, without the previous messages. **Clear conversation** clears the in-memory conversation separately. Neither command removes copies in the clipboard or elsewhere.

Logs are outside the project, its checkpoints and Layerwork backups. They never become part of a ChatGPT request. They cannot recover messages from before logging was enabled.

**Copy log location** gives you the actual folder. The files use one JSON record per line. Read `debug.1.log` first, then `debug.log` for the newest activity. The default locations are below.

| Platform | Local folder |
| --- | --- |
| Ubuntu | `~/.local/share/layerwork/debug-logs/` |
| macOS | `~/Library/Application Support/Layerwork/debug-logs/` |
| Windows | `%LOCALAPPDATA%\Layerwork\debug-logs\` |

If you set `XDG_DATA_HOME`, the folder is `layerwork/debug-logs` under that location.

If **Debug logs** warns that events may be missing, choose **Refresh**. Other windows can briefly keep the files busy. Check that your account can write to the log folder and that the disk has free space. A missing entry alone cannot tell you whether an edit was applied. Check the draft or export history before repeating the action.

## Share an offline report

In **Settings → Diagnostics**, choose **Preview diagnostics** to check the library database and knowledge notes table read-only. The local guidance uses tool status, provider configuration, fit warnings and logging status. No provider request runs. The search timing measures a single fixed query against the local full-text index. An absent knowledge database produces no timing.

Inspect the JSON before choosing **Copy report** or **Save report locally**. The file is stored under the application data folder in `diagnostics`. The saved bytes match the displayed JSON. **Discard preview** dismisses the report without writing anything. The report omits account labels, file paths, model IDs, projects, prompts, chat, photos, raw command output and debug logs. Review even a sanitized report before sharing it.

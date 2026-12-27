//! Google's Antigravity CLI exposes photos over the Agent Client Protocol.
//! Expose no client capabilities and accept only text from a fresh session.
use super::*;

pub(super) fn configure(
    command: &mut Command,
    cwd: &Path,
    model: &str,
    instructions: &str,
) -> Result<()> {
    let dir = cwd.join(".agents/agents");
    std::fs::create_dir_all(&dir)?;
    let name = format!("layerwork-{}", uuid::Uuid::new_v4().simple());
    // Only fixed Layerwork instructions and an allowlisted tier go to disk.
    // Send the actual request and images inline, over stdin.
    let definition = format!(
        "---
name: {name}
description: Return a single Layerwork design proposal for local review.
mainAgent: true
subagent: false
excludeDefaultComponents: true
tools: []
mcpServers: []
hooks: []
plugins: []
rules: []
skills: []
agents: []
commandExecutionPolicy: 'off'
model: {model}
---
{instructions}"
    );
    std::fs::write(dir.join(format!("{name}.md")), definition)?;
    command.args(["acp", "--agent", &name, "--sandbox", "--disable-telemetry"]);
    Ok(())
}

async fn exchange(
    pipe: &mut Pipe,
    id: u8,
    method: &str,
    params: Value,
    answer: &mut String,
) -> Result<Value> {
    pipe.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
        .await?;
    loop {
        let event = pipe.next().await?;
        ensure!(event["jsonrpc"] == "2.0", INVALID);
        if event["method"].is_null() {
            ensure!(event["id"] == id, INVALID);
            ensure!(event["error"].is_null(),
                "Antigravity CLI could not complete this request. Check agy acp --login, the selected model and your quota.");
            ensure!(event["result"].is_object(), INVALID);
            return Ok(event["result"].clone());
        }
        // A server may send session metadata before returning session/new.
        // Never service permissions, filesystem, terminal, or other requests.
        ensure!(
            event["id"].is_null() && event["method"] == "session/update",
            TOOL
        );
        let update = &event["params"]["update"];
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                ensure!(
                    method == "session/prompt"
                        && event["params"]["sessionId"] == params["sessionId"]
                        && update["content"]["type"] == "text",
                    INVALID
                );
                answer.push_str(update["content"]["text"].as_str().context(INVALID)?);
                ensure!(answer.len() <= MAX_ANSWER, INVALID);
            }
            Some("tool_call" | "tool_call_update") => bail!(TOOL),
            _ => {} // Ignore thoughts, plan, echoed input, usage and session metadata.
        }
    }
}

pub(super) async fn request(
    pipe: &mut Pipe,
    cwd: &Path,
    text: &str,
    images: &[Image],
) -> Result<String> {
    let mut answer = String::new();
    let init = exchange(
        pipe,
        1,
        "initialize",
        json!({"protocolVersion":1,"clientCapabilities":{}}),
        &mut answer,
    )
    .await?;
    ensure!(init["protocolVersion"] == 1, INVALID);
    ensure!(
        images.is_empty() || init["agentCapabilities"]["promptCapabilities"]["image"] == true,
        "This Antigravity CLI does not accept images. Update it or remove the photos."
    );
    let session = exchange(
        pipe,
        2,
        "session/new",
        json!({"cwd":cwd,"mcpServers":[]}),
        &mut answer,
    )
    .await?;
    let session_id = session["sessionId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context(INVALID)?;
    let mut prompt = vec![json!({"type":"text","text":text})];
    for image in images {
        prompt.push(
            json!({"type":"image","mimeType":image.mime,"data":STANDARD.encode(&image.bytes)}),
        );
    }
    let done = exchange(
        pipe,
        3,
        "session/prompt",
        json!({"sessionId":session_id,"prompt":prompt}),
        &mut answer,
    )
    .await?;
    ensure!(done["stopReason"] == "end_turn", INVALID);
    Ok(answer)
}

//! One request per local CLI process. No credential reads, command shell,
//! project working directory, transcript replay, or automatic retries.
use super::Provider;
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use layerwork_chatgpt::Image;
use serde_json::{json, Value};
use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Take},
    process::{ChildStdin, ChildStdout, Command},
    time::sleep,
};

mod gemini;
#[cfg(all(test, unix))]
mod tests;

const MAX_STREAM: u64 = 4 * 1024 * 1024;
const MAX_ANSWER: usize = 128 * 1024;
const INVALID: &str = "The assistant CLI returned an incomplete or unsupported response. Check the CLI version and sign-in.";
const TOOL: &str = "The assistant requested a tool. Ask for a Layerwork proposal only.";

pub(super) fn find(provider: Provider) -> Option<PathBuf> {
    let binary = match provider {
        Provider::Gemini => "agy",
        Provider::Claude => "claude",
        _ => return None,
    };
    let mut dirs = Vec::new();
    if let Ok(home) = crate::platform::home() {
        dirs.push(home.join(".local/bin"));
        if provider == Provider::Gemini {
            dirs.push(home.join(".antigravity/antigravity-cli/bin"));
        }
    }
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path));
    }
    #[cfg(target_os = "macos")]
    dirs.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            let file = dir.join(format!("{binary}{}", env::consts::EXE_SUFFIX));
            let meta = file.metadata().ok()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o111 == 0 {
                    return None;
                }
            }
            meta.is_file().then_some(file)
        })
}

struct Pipe {
    input: ChildStdin,
    output: BufReader<Take<ChildStdout>>,
}

impl Pipe {
    async fn send(&mut self, value: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&value)?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| anyhow!(INVALID))
    }

    async fn next(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        self.output
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| anyhow!(INVALID))?;
        ensure!(
            self.output.get_ref().limit() != 0,
            "The CLI response exceeded 4 MiB."
        );
        serde_json::from_slice(&line).map_err(|_| anyhow!(INVALID))
    }
}

pub(super) fn complete(
    provider: Provider,
    program: &Path,
    model: &str,
    instructions: &str,
    text: &str,
    images: &[Image],
    cancel: &AtomicBool,
) -> Result<String> {
    ensure!(!cancel.load(Ordering::Acquire), "Canceled");
    ensure!(
        program.is_absolute() && provider.models().contains(&model),
        "Choose a supported CLI and model."
    );
    ensure!(
        text.len() + instructions.len() <= 128 * 1024
            && images.len() <= 8
            && images.iter().map(|image| image.bytes.len()).sum::<usize>() <= 16 * 1024 * 1024,
        "Request exceeds assistant input limits."
    );
    let scratch = tempfile::tempdir()?;
    let mut command = Command::from(layerwork_fs::console_command(program));
    // A desktop started in a development shell can inherit API keys or
    // unrelated service credentials. Only pass platform, CLI discovery,
    // certificate, proxy, and user-session variables. Each CLI handles its
    // own sign-in using the OS account and its normal config directory.
    command.env_clear();
    for key in [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "USERPROFILE",
        "SystemRoot",
        "WINDIR",
        "ComSpec",
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMDATA",
        "TMP",
        "TEMP",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    match provider {
        Provider::ChatGPT
        | Provider::Grok
        | Provider::Bedrock
        | Provider::Ollama
        | Provider::Compatible => bail!("Choose a CLI provider."),
        Provider::Gemini => gemini::configure(&mut command, scratch.path(), model, instructions)?,
        Provider::Claude => {
            // --bare would disable CLI-managed subscription sign-in. Restricted
            // mode keeps login in Claude Code while ignoring project settings.
            command.args([
                "--print",
                "--restricted",
                "--tools",
                "",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--max-turns",
                "1",
                "--model",
                model,
                "--system-prompt",
                instructions,
            ]);
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut child = command.current_dir(scratch.path()).stdin(Stdio::piped())
            .stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true)
            .spawn().context("Could not start the selected CLI. Check the installation.")?;
        let mut pipe = Pipe {
            input: child.stdin.take().context(INVALID)?,
            output: BufReader::new(child.stdout.take().context(INVALID)?.take(MAX_STREAM + 1)),
        };
        let response = async {
            if provider == Provider::Gemini {
                gemini::request(&mut pipe, scratch.path(), text, images).await
            } else {
                let result = claude(pipe, text, images).await?;
                ensure!(child.wait().await?.success(), INVALID);
                Ok(result)
            }
        };
        let result = tokio::select! {
            result = response => result,
            _ = sleep(Duration::from_secs(180)) => Err(anyhow!("Assistant CLI timed out.")),
            _ = async { while !cancel.load(Ordering::Acquire) { sleep(Duration::from_millis(40)).await; } } =>
                Err(anyhow!("Canceled")),
        };
        // ACP servers normally stay alive between turns. Terminate and reap
        // even if the peer stalls during input or the response is rejected.
        let _ = child.kill().await;
        let answer = result?;
        ensure!(!answer.trim().is_empty() && answer.len() <= MAX_ANSWER, INVALID);
        Ok(answer)
    })
}

async fn claude(pipe: Pipe, text: &str, images: &[Image]) -> Result<String> {
    let mut content: Vec<_> = images.iter().map(|image| json!({
        "type":"image","source":{"type":"base64","media_type":image.mime,"data":STANDARD.encode(&image.bytes)}
    })).collect();
    content.push(json!({"type":"text","text":text}));
    // The CLI can write startup metadata before reading a large photo
    // packet. Drain stdout concurrently so neither pipe can fill and stall.
    let Pipe { mut input, output } = pipe;
    let write = async move {
        let mut data = serde_json::to_vec(
            &json!({"type":"user","message":{"role":"user","content":content}}),
        )?;
        data.push(b'\n');
        input.write_all(&data).await.map_err(|_| anyhow!(INVALID))
    };
    let (_, answer) = tokio::try_join!(write, claude_result(output))?;
    Ok(answer)
}

async fn claude_result(mut output: BufReader<Take<ChildStdout>>) -> Result<String> {
    let mut answer = None;
    let mut line = Vec::new();
    while output.read_until(b'\n', &mut line).await? > 0 {
        ensure!(
            output.get_ref().limit() != 0,
            "The CLI response exceeded 4 MiB."
        );
        let event: Value = serde_json::from_slice(&line).map_err(|_| anyhow!(INVALID))?;
        line.clear();
        match event["type"].as_str() {
            Some("result") => {
                ensure!(answer.is_none() && event["subtype"] == "success" && event["is_error"] == false,
                    "Claude Code could not complete the request. Check sign-in and usage in claude.");
                answer = Some(event["result"].as_str().context(INVALID)?.to_owned());
            }
            Some("assistant") => ensure!(
                !event["message"]["content"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["type"] == "tool_use")),
                TOOL
            ),
            Some("system" | "rate_limit_event") => {}
            _ => bail!(INVALID),
        }
    }
    answer.context(INVALID)
}

use super::*;
use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

fn run(provider: Provider, script: &str, cancel: &AtomicBool) -> Result<String> {
    let temp = tempfile::tempdir()?;
    let program = temp.path().join("fake assistant");
    fs::write(
        &program,
        format!(
            "#!/usr/bin/env python3\nimport json, sys, os\nfrom pathlib import Path\nassert not any(k in os.environ for k in (\"ANTHROPIC_API_KEY\", \"GEMINI_API_KEY\", \"OPENAI_API_KEY\", \"GOOGLE_API_KEY\"))\n{script}\n"
        ),
    )?;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
    complete(
        provider,
        &program,
        provider.models()[0],
        "Fixed instructions",
        "private request",
        &[Image {
            mime: "image/jpeg".into(),
            bytes: vec![255, 216, 255],
        }],
        cancel,
    )
}

#[test]
fn claude_reads_only_the_final_success_and_receives_inlined_media() -> Result<()> {
    let answer = run(
        Provider::Claude,
        r#"
assert "private request" not in sys.argv and not list(Path.cwd().iterdir())
assert sys.argv[sys.argv.index("--tools")+1] == ""
assert "--restricted" in sys.argv and "--strict-mcp-config" in sys.argv
assert "--no-session-persistence" in sys.argv
message = json.loads(sys.stdin.read())["message"]
assert message["content"] == [{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"/9j/"}},{"type":"text","text":"private request"}]
print(json.dumps({"type":"assistant","message":{"content":[{"type":"text","text":"draft"}]}}))
print(json.dumps({"type":"result","is_error":False,"subtype":"success","result":"final"}))
"#,
        &Default::default(),
    )?;
    assert_eq!(answer, "final");
    Ok(())
}

const ACP: &str = r#"
assert sys.argv[1] == "acp"
agent = sys.argv[sys.argv.index("--agent")+1]
settings = Path(".agents/agents",agent+".md").read_text()
assert "tools: []" in settings and "excludeDefaultComponents: true" in settings
assert "private request" not in settings and "Fixed instructions" in settings
def emit(**data):
    print(json.dumps(dict(jsonrpc="2.0",**data)),flush=True)
def receive(method):
    msg=json.loads(input())
    assert msg["method"]==method
    return msg
init=receive("initialize")
assert init["params"]["clientCapabilities"] == {}
emit(id=init["id"],result={"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":True}}})
start=receive("session/new")
assert start["params"]["mcpServers"]==[] and os.path.samefile(start["params"]["cwd"], os.getcwd())
emit(id=start["id"],result={"sessionId":"scratch"})
prompt=receive("session/prompt")
assert prompt["params"]["sessionId"]=="scratch"
assert prompt["params"]["prompt"] == [{"text":"private request","type":"text"},{"type":"image","mimeType":"image/jpeg","data":"/9j/"}]
def update(kind,text):
    emit(method="session/update", params={"sessionId":"scratch","update":{"sessionUpdate":kind,"content":{"type":"text","text":text}}})
"#;

#[test]
fn gemini_never_grants_permissions_or_accepts_a_partial_turn() -> Result<()> {
    let ask = |last: &str| {
        run(
            Provider::Gemini,
            &format!("{ACP}\n{last}"),
            &Default::default(),
        )
    };
    assert_eq!(
        ask(r#"
update("agent_thought_chunk","private thought")
update("agent_message_chunk","Hello")
update("agent_message_chunk"," world")
emit(id=prompt["id"],result={"stopReason":"end_turn"})
"#)?,
        "Hello world"
    );
    for last in [
        r#"emit(method="session/request_permission",id=21,params={})"#,
        r#"update("tool_call","private tool")"#,
        r#"update("agent_message_chunk","partial")"#,
        r#"emit(id=prompt["id"],result={"stopReason":"max_tokens"})"#,
        r#"emit(id=prompt["id"],error={"code":-32000,"message":"private details"})"#,
    ] {
        let error = ask(last).unwrap_err().to_string();
        assert!(!error.contains("private"), "{error}");
    }
    Ok(())
}

#[test]
fn cli_rejects_oversize_ambiguous_or_failed_results_and_cancels_a_stalled_process() {
    for script in [
        "print('x' * 4200000)",
        "print('private CLI error',file=sys.stderr); sys.exit(1)",
        "print(json.dumps(dict(type='result',is_error=False,subtype='success',result='partial')));sys.exit(7)",
        "for i in range(2): print(json.dumps(dict(type='result',is_error=False,subtype='success',result=str(i))))",
    ] {
        let err = run(Provider::Claude,script,&Default::default()).unwrap_err();
        assert!(!format!("{err:#}").contains("private"));
    }
    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            cancel.store(true, Ordering::Release);
        });
        let err = run(Provider::Claude, "import time; time.sleep(15)", &cancel).unwrap_err();
        assert_eq!(err.to_string(), "Canceled");
    });
    assert!(start.elapsed() < Duration::from_secs(5));
}

use super::*;
#[cfg(target_os = "linux")]
use std::{env, process::Command, time::Duration};

fn model(slug: &str) -> Model {
    Model {
        slug: slug.into(),
        display_name: slug.to_uppercase(),
    }
}

fn account(id: &str) -> Account {
    Account {
        id: id.into(),
        label: id.into(),
        signed_in: true,
        plan_enabled: true,
        selected: true,
        model: Some(model("chosen")),
        welcome: false,
    }
}

#[test]
fn restoring_is_local_and_survives_opening_a_project() {
    let ctx = egui::Context::default();
    let mut a = Assistant::default();
    a.restore_account(&ctx, false);
    assert!(matches!(a.lookup, Lookup::Pending));
    let (tx, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    a.lookup = Lookup::Reading {
        receiver,
        trace: Trace::default(),
        cancel: cancel.clone(),
    };
    a.reset_project();
    assert!(!cancel.load(Ordering::Relaxed));
    a.input.prompt = "unsent".into();
    tx.send(Ok(vec![account("first")])).unwrap();
    a.restore_account(&ctx, false);
    assert!(a.connected());
    assert_eq!(a.model, Some(model("chosen")));
    assert!(a.flight.is_none() && !a.welcome);
    assert_eq!(a.input.prompt, "unsent");

    a.apply_models(&ctx, vec![model("other"), model("chosen")]);
    assert_eq!(a.model, Some(model("chosen")));
    a.apply_models(&ctx, vec![model("other")]);
    assert!(a.model.is_none());
    assert!(a.status.contains("unavailable"));
    assert!(a.flight.is_none());
    a.restore_selection(vec![account("first")]);
    assert!(a.model.is_none());
}

#[test]
fn refreshing_after_sign_out_cannot_switch_accounts_or_reuse_chat() {
    let mut a = Assistant::default();
    a.restore_selection(vec![account("first")]);
    a.turns.push(("private question".into(), "answer".into()));
    let mut previous = account("first");
    previous.signed_in = false;
    previous.plan_enabled = false;
    previous.selected = false;
    a.restore_selection(vec![previous, account("second")]);
    assert!(a.current.is_none() && a.model.is_none());
    assert_eq!(a.accounts.len(), 2);
    assert!(a.turns.is_empty());
    assert!(a.flight.is_none());
}

#[test]
fn a_lookup_blocks_sends_and_never_replays_the_unsent_prompt() {
    let ctx = egui::Context::default();
    let mut a = Assistant::default();
    a.restore_selection(vec![account("first")]);
    a.input.prompt = "Draft".into();
    let (sender, receiver) = mpsc::channel();
    a.lookup = Lookup::Reading {
        receiver,
        trace: Trace::default(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    assert!(a.send_target().is_err());
    sender.send(Ok(vec![account("first")])).unwrap();
    a.restore_account(&ctx, true);
    assert!(a.send_target().is_ok());
    assert_eq!(a.input.prompt, "Draft");
    assert!(a.flight.is_none() && a.packet.is_none() && a.response.is_none());
}

#[test]
fn an_unavailable_keyring_does_not_block_offline_work_or_loop() {
    let ctx = egui::Context::default();
    let (tx, receiver) = mpsc::channel();
    let mut a = Assistant::default();
    a.input.prompt = "Local preview".into();
    a.lookup = Lookup::Reading {
        receiver,
        trace: Trace::default(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    tx.send(Err(anyhow!("Keyring locked"))).unwrap();
    a.restore_account(&ctx, true);
    a.restore_account(&ctx, true);
    assert!(matches!(a.lookup, Lookup::Failed(_)));
    assert_eq!(a.input.prompt, "Local preview");
    assert!(!a.connected() && a.flight.is_none());
}

#[test]
fn lookup_logs_the_outcome_without_account_details_or_raw_errors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut a = Assistant::default();
    a.log = diagnostics::Log::new(dir.path().join("logs"));
    a.log.set_enabled(true)?;
    for result in [
        Ok(vec![account("private-user")]),
        Err(anyhow!("Keyring locked for private-user")),
    ] {
        let (tx, receiver) = mpsc::channel();
        a.lookup = Lookup::Reading {
            receiver,
            cancel: Default::default(),
            trace: a.log.start("Check saved ChatGPT accounts"),
        };
        tx.send(result)?;
        a.restore_account(&ctx, true);
    }
    let log = a.log.read()?;
    assert!(log.contains("Saved account and model restored"));
    assert!(log.contains("failed"));
    assert!(!log.contains("interrupted"));
    assert!(!log.contains("private-user") && !log.contains("chosen"));
    Ok(())
}

// Run the real Secret Service adapter against a private bus, with no browser,
// network requests, project files or access to the user's accounts.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires dbus-run-session, gnome-keyring-daemon and secret-tool"]
fn ubuntu_keyring_upgrade() -> Result<()> {
    const CHILD: &str = "LAYERWORK_TEST_KEYRING_HOME";
    let Some(home) = env::var_os(CHILD) else {
        let home = tempfile::tempdir()?;
        let test = std::thread::current().name().unwrap().to_owned();
        let output = Command::new("timeout")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", home.path())
            .env(CHILD, home.path())
            .current_dir(home.path())
            .args(["30s", "dbus-run-session", "--", "sh", "-eu", "-c", r#"
                export XDG_RUNTIME_DIR="$HOME/run" XDG_DATA_HOME="$HOME/data"
                mkdir -m 700 "$XDG_RUNTIME_DIR" "$XDG_DATA_HOME"
                printf test | gnome-keyring-daemon --unlock --components=secrets
                test -d "$XDG_DATA_HOME/keyrings"
                secret-tool store --label=Fixture application layerwork service chatgpt version 1 <<'JSON'
                {"host":"fixture","welcomed":true,"entries":[
                    {"id":"old-a","client_id":"a","session":{"access":"a","expires_at":4102444800,"scope":"resource.invoke chatgpt.tokens.use.direct","nonce":"a"}},
                    {"id":"old-b","client_id":"b","session":{"access":"b","expires_at":4102444800,"scope":"resource.invoke chatgpt.tokens.use.direct","nonce":"b"}}
                ]}
JSON
                exec "$1" --ignored --exact "$2" --nocapture
            "#, "private-keyring"])
            .arg(env::current_exe()?)
            .arg(test)
            .output()?;
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return Ok(());
    };
    assert_eq!(PathBuf::from(home), env::current_dir()?);
    let ctx = egui::Context::default();
    let reopen = || {
        let mut app = App::new(&ctx, None);
        app.collect_assistant(&ctx);
        assert!(matches!(app.assistant.lookup, Lookup::Pending));
        app.panel = Panel::Settings;
        app.collect_assistant(&ctx);
        while app.assistant.checking_accounts() {
            thread::sleep(Duration::from_millis(5));
            app.collect_assistant(&ctx);
        }
        let a = app.assistant;
        assert!(matches!(a.lookup, Lookup::Done));
        assert!(a.flight.is_none());
        a
    };
    let cancel = AtomicBool::new(false);
    let first = reopen();
    assert_eq!(first.accounts.len(), 2);
    assert!(first.current.is_none());
    chat::select_account("old-b", &cancel)?;
    let mut active = reopen();
    assert_eq!(active.current.as_ref().unwrap().id, "old-b");
    active.model = Some(model("chosen"));
    active.save_model(&ctx);
    while active.flight.is_some() {
        thread::sleep(Duration::from_millis(5));
        active.receive(&ctx);
    }
    assert!(!active.error, "{}", active.status);
    drop(active);
    assert_eq!(reopen().model, Some(model("chosen")));
    chat::select_account("old-a", &cancel)?;
    assert!(reopen().model.is_none());
    chat::remember_model("old-a", &model("other"), &cancel)?;
    assert_eq!(reopen().model, Some(model("other")));
    chat::select_account("old-b", &cancel)?;
    assert_eq!(reopen().model, Some(model("chosen")));
    // Neither synthetic session has a refresh token, so sign-out is local.
    assert!(chat::sign_out("old-b", &cancel)?);
    assert!(chat::remember_model("old-b", &model("stale"), &cancel).is_err());
    let signed_out = reopen();
    assert!(signed_out.current.is_none() && signed_out.model.is_none());
    assert!(signed_out.accounts[0].signed_in && !signed_out.accounts[1].signed_in);
    assert_eq!(signed_out.accounts[0].model, Some(model("other")));
    Ok(())
}

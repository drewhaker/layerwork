//! Passive local discovery. Only an explicit version check may launch a tool.
//! Never pass a project, prompts, or inherited authentication variables.
use super::*;
use crate::skin::{action, strong, GREEN};
use std::{
    env, fs,
    io::Read,
    process::Stdio,
    time::{Duration, Instant},
};

const PROVIDERS: [(&str, &str, &str); 3] = [
    (
        "claude",
        "Claude Code",
        "Assistant requests through the Claude CLI",
    ),
    (
        "agy",
        "Antigravity",
        "Gemini requests through the ACP interface",
    ),
    ("ollama", "Ollama", "Local model management"),
];

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    #[cfg(windows)]
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    path.is_absolute() && meta.is_file()
}

fn search(binary: &str, provider: bool) -> Option<PathBuf> {
    let mut dirs = vec![];
    if provider {
        if let Ok(home) = crate::platform::home() {
            dirs.push(home.join(".local/bin"));
            if binary == "agy" {
                dirs.push(home.join(".antigravity/antigravity-cli/bin"));
            }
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
    let name = format!("{binary}{}", env::consts::EXE_SUFFIX);
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&name))
        .find(|p| executable(p))
}

fn preference(binary: &str) -> Result<PathBuf> {
    anyhow::ensure!(
        PROVIDERS.iter().any(|entry| entry.0 == binary),
        "Unknown provider CLI"
    );
    Ok(preferences::config_dir()?.join(format!("{binary}-path")))
}

fn saved(binary: &str) -> Result<String> {
    match fs::read_to_string(preference(binary)?) {
        Ok(value) => Ok(value),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err.into()),
    }
}

// A missing manual override never redirects requests to a different binary.
pub(in crate::desktop) fn provider_cli(binary: &str) -> Option<PathBuf> {
    let path = saved(binary).ok()?;
    if path.is_empty() {
        return search(binary, true);
    }
    let path = PathBuf::from(path);
    executable(&path).then_some(path)
}

fn set_provider_cli(binary: &str, value: &str) -> Result<()> {
    let path = value.trim();
    anyhow::ensure!(
        path.is_empty() || (!path.chars().any(char::is_control) && executable(Path::new(path))),
        "Enter an absolute path to an executable file or leave it blank to detect automatically."
    );
    preferences::write_config(&preference(binary)?, path.as_bytes())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Git,
    Step,
    Slicer(Slicer),
    Provider(&'static str),
}

impl Tool {
    fn title(self) -> &'static str {
        match self {
            Self::Git => "Git",
            Self::Step => "STEP reader",
            Self::Slicer(s) => s.name(),
            Self::Provider(binary) => PROVIDERS.iter().find(|entry| entry.0 == binary).unwrap().1,
        }
    }
    fn purpose(self) -> String {
        match self {
            Self::Git => "Required for checkpoints and project history · Git 2.28 or later".into(),
            Self::Step => {
                "Optional CAD import · reinstall the complete Layerwork package if missing".into()
            }
            Self::Slicer(s) => format!(
                "Editable project handoff · up to {} plates · configure in Export",
                s.max_plates()
            ),
            Self::Provider(binary) => PROVIDERS
                .iter()
                .find(|entry| entry.0 == binary)
                .unwrap()
                .2
                .into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Missing,
    Incompatible,
    Detected,
    Version(String),
    Failed,
}

impl Status {
    fn label(&self) -> String {
        match self {
            Self::Missing => "Missing · install locally or check the path".into(),
            Self::Incompatible => "Incompatible · check permissions, type and version".into(),
            Self::Detected => "Found · version unchecked".into(),
            Self::Version(v) => format!("Reported version {v}"),
            Self::Failed => "Check failed · verify the program manually".into(),
        }
    }
}

struct Entry {
    tool: Tool,
    path: Option<PathBuf>,
    status: Status,
}

impl Entry {
    fn new(tool: Tool, path: Option<PathBuf>) -> Self {
        let status = match &path {
            None => Status::Missing,
            Some(p) if executable(p) => Status::Detected,
            Some(p) => match p.try_exists() {
                Ok(false) => Status::Missing,
                Ok(true) => Status::Incompatible,
                Err(_) => Status::Failed,
            },
        };
        Self { tool, path, status }
    }
    fn provider(binary: &'static str) -> Self {
        let tool = Tool::Provider(binary);
        match saved(binary) {
            Ok(path) if !path.is_empty() => Self::new(tool, Some(path.into())),
            Ok(_) => Self::new(tool, provider_cli(binary)),
            Err(_) => Self {
                tool,
                path: None,
                status: Status::Failed,
            },
        }
    }
    fn slicer(s: Slicer, location: &studio::Location) -> Self {
        let effective = PathBuf::from(location.executable());
        let target = layerwork_studio::executable_path(&effective).unwrap_or(effective);
        let path = if target.is_absolute() {
            Some(target)
        } else {
            target
                .to_str()
                .filter(|value| Path::new(value).components().count() == 1)
                .and_then(|name| search(name, false))
        };
        Self::new(Tool::Slicer(s), path)
    }
}

// Extract only a short numeric version. Raw program output is neither shown
// nor logged, even on failure.
fn parse_version(tool: Tool, output: &[u8]) -> Status {
    let text = String::from_utf8_lossy(output);
    let Some(version) = text
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|s| s.trim_matches('.'))
        .find(|s| {
            s.len() <= 32
                && (2..=4).contains(&s.split('.').count())
                && s.split('.').all(|n| n.parse::<u32>().is_ok())
        })
    else {
        return Status::Failed;
    };
    let mut parts = version.split('.').map(|x| x.parse::<u32>().unwrap());
    let pair = (parts.next().unwrap(), parts.next().unwrap());
    if tool == Tool::Git && pair < (2, 28) {
        return Status::Incompatible;
    }
    Status::Version(version.to_owned())
}

fn version(tool: Tool, path: &Path, timeout: Duration) -> Result<Status> {
    anyhow::ensure!(executable(path), "Unavailable executable");
    let temp = tempfile::tempdir()?;
    let mut cmd = layerwork_fs::console_command(path);
    cmd.env_clear()
        .arg("--version")
        .current_dir(temp.path())
        .env("HOME", temp.path())
        .env("USERPROFILE", temp.path())
        .env("XDG_CONFIG_HOME", temp.path())
        .env("XDG_DATA_HOME", temp.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for var in ["PATH", "SystemRoot", "WINDIR", "TMPDIR", "TEMP", "TMP"] {
        if let Some(value) = env::var_os(var) {
            cmd.env(var, value);
        }
    }
    // A recently installed executable can still have a writer while another
    // process is forking. Retry only this transient, pre-exec failure.
    let started = Instant::now();
    let mut child = loop {
        match cmd.spawn() {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && started.elapsed() < timeout.min(Duration::from_millis(200)) =>
            {
                thread::sleep(Duration::from_millis(5));
            }
            result => break result?,
        }
    };
    let stdout = child.stdout.take().context("No version channel")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        if stdout.take(8193).read_to_end(&mut output).is_ok() && output.len() <= 8192 {
            let _ = tx.send(output);
        }
    });
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(Some(_)) => return Ok(Status::Failed),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(Status::Failed);
            }
        }
    }
    let bytes = rx.recv_timeout(timeout.saturating_sub(started.elapsed()))?;
    Ok(parse_version(tool, &bytes))
}

#[derive(Default)]
pub(super) struct Integrations {
    entries: Vec<Entry>,
    running: Option<(usize, mpsc::Receiver<Status>)>,
    manual: BTreeMap<&'static str, String>,
    notice: String,
    sqlite: String,
}

impl Integrations {
    pub(super) fn summary(
        &mut self,
        locations: &mut BTreeMap<Slicer, studio::Location>,
    ) -> BTreeMap<&'static str, &'static str> {
        if self.entries.is_empty() {
            self.scan(locations);
        }
        self.entries
            .iter()
            .map(|entry| {
                let status = match entry.status {
                    Status::Missing => "missing",
                    Status::Incompatible => "incompatible",
                    Status::Detected => "detected",
                    Status::Version(_) => "version_read",
                    Status::Failed => "check_failed",
                };
                (entry.tool.title(), status)
            })
            .collect()
    }

    fn scan(&mut self, locations: &mut BTreeMap<Slicer, studio::Location>) {
        self.sqlite = layerwork_storage::check_search_runtime()
            .map(|s| format!("SQLite {s} · full-text search available"))
            .unwrap_or_else(|_| {
                "SQLite check failed · reinstall the current Layerwork package".into()
            });
        let step = env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name(format!("layerwork-step{}", env::consts::EXE_SUFFIX)));
        self.entries = vec![
            Entry::new(Tool::Git, search("git", false)),
            Entry::new(Tool::Step, step),
        ];
        for (&s, location) in locations.iter_mut() {
            location.rescan();
            self.entries.push(Entry::slicer(s, location));
        }
        for (binary, _, _) in PROVIDERS {
            self.entries.push(Entry::provider(binary));
            self.manual
                .entry(binary)
                .or_insert_with(|| saved(binary).unwrap_or_default());
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((index, rx)) = &self.running {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                result => {
                    self.entries[*index].status = result.unwrap_or(Status::Failed);
                    self.running = None;
                }
            }
        }
    }
}

impl App {
    pub(super) fn integration_preferences(&mut self, ui: &mut egui::Ui) {
        let checks = &mut self.integrations;
        checks.poll(ui.ctx());
        ui.add_space(22.);
        ui.separator();
        ui.label("Local 3MF files work without a slicer or an assistant. Rescan checks installed paths. Check version runs the selected executable with --version. Only check programs you trust.");
        let rescan = ui
            .add_enabled_ui(checks.running.is_none(), |ui| {
                action(ui, "Rescan", "", 118., 39., false).clicked()
            })
            .inner;
        if checks.entries.is_empty() || rescan {
            checks.scan(&mut self.locations);
            checks.notice.clear();
        }
        ui.label(&checks.sqlite);
        let mut refresh = false;
        for (index, entry) in checks.entries.iter().enumerate() {
            ui.push_id(index, |ui| {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(strong(entry.tool.title(), 21.));
                    if entry.tool == Tool::Step && entry.status == Status::Detected {
                        ui.colored_label(GREEN, "Found");
                    } else if checks.running.as_ref().is_some_and(|(i, _)| *i == index) {
                        ui.label("Checking…");
                    } else {
                        ui.label(entry.status.label());
                        if let Some(path) = entry
                            .path
                            .as_ref()
                            .filter(|p| entry.tool != Tool::Step && executable(p))
                        {
                            if ui
                                .add_enabled(
                                    checks.running.is_none(),
                                    egui::Button::new("Check version"),
                                )
                                .clicked()
                            {
                                let (tx, rx) = mpsc::channel();
                                let path = path.clone();
                                let tool = entry.tool;
                                let ctx = ui.ctx().clone();
                                checks.running = Some((index, rx));
                                thread::spawn(move || {
                                    let result = version(tool, &path, Duration::from_secs(5))
                                        .unwrap_or(Status::Failed);
                                    let _ = tx.send(result);
                                    ctx.request_repaint();
                                });
                            }
                        }
                    }
                });
                ui.label(entry.tool.purpose());
                if let Some(path) = &entry.path {
                    ui.weak(path.display().to_string());
                }
                if let Tool::Provider(binary) = entry.tool {
                    let text = checks.manual.get_mut(binary).unwrap();
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(text)
                                .hint_text("Automatic · or absolute executable path")
                                .desired_width((ui.available_width() - 158.).max(152.)),
                        );
                        if ui
                            .add_enabled(
                                checks.running.is_none(),
                                egui::Button::new("Save CLI path"),
                            )
                            .clicked()
                        {
                            checks.notice = match set_provider_cli(binary, text) {
                                Ok(()) => {
                                    refresh = true;
                                    format!("{} path saved", entry.tool.title())
                                }
                                Err(err) => err.to_string(),
                            };
                        }
                        if ui.button("Reset field").clicked() {
                            *text = saved(binary).unwrap_or_default();
                        }
                    });
                }
            });
        }
        if refresh {
            checks.scan(&mut self.locations);
        }
        if !checks.notice.is_empty() {
            ui.label(&checks.notice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_search_and_version_checks() -> Result<()> {
        assert!(!layerwork_storage::check_search_runtime()?.is_empty());
        assert_eq!(
            parse_version(Tool::Git, b"git version 2.27.1"),
            Status::Incompatible
        );
        assert_eq!(
            parse_version(Tool::Git, b"git version 2.28.0.windows.1"),
            Status::Version("2.28.0".into())
        );
        assert_eq!(
            parse_version(Tool::Provider("agy"), b"could not start"),
            Status::Failed
        );
        assert!(provider_cli("../not-a-provider").is_none());
        assert_eq!(Entry::new(Tool::Git, None).status, Status::Missing);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn detecting_never_executes_and_version_checks_time_out() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let program = temp.path().join("mock tool");
        let tool = Tool::Provider("claude");
        assert_eq!(
            Entry::new(tool, Some(program.clone())).status,
            Status::Missing
        );
        fs::write(&program,b"#!/bin/sh\ntest \"$1\" = --version || exit 1\ntest -z \"$USER\" || exit 1\necho 'test cli 2.5.3'\n")?;
        assert_eq!(
            Entry::new(tool, Some(program.clone())).status,
            Status::Incompatible
        );
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
        assert_eq!(
            Entry::new(tool, Some(program.clone())).status,
            Status::Detected
        );
        assert_eq!(
            version(tool, &program, Duration::from_secs(2))?,
            Status::Version("2.5.3".into())
        );
        let program = temp.path().join("slow tool");
        fs::write(&program, b"#!/bin/sh\nexec sleep 2\n")?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
        assert_eq!(
            version(tool, &program, Duration::from_millis(50))?,
            Status::Failed
        );
        Ok(())
    }
}

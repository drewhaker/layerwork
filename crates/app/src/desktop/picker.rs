//! Choose imported assets, a project library root or the Studio path.
//! Projects themselves always use the managed project library.
use super::*;

fn photo_title(kind: Pick) -> &'static str {
    if matches!(kind, Pick::AiPhoto) {
        "Choose photos"
    } else {
        "Choose photo"
    }
}

#[cfg(target_os = "linux")]
pub(super) fn choose(kind: Pick) -> Result<Vec<String>> {
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection");
    let multiple = matches!(kind, Pick::AiPhoto | Pick::ModelFile);
    if multiple {
        // Zenity returns normalized absolute paths. Separating them with "/"
        // gives "//" at each boundary without reserving a filename character.
        cmd.args(["--multiple", "--separator=/"]);
    }
    match kind {
        Pick::ProjectLocation => {
            cmd.args(["--directory", "--title=Choose project location"]);
        }
        Pick::ModelFile => {
            cmd.args([
                "--file-filter=Models | *.stl *.STL *.3mf *.3MF *.step *.STEP *.stp *.STP",
                "--title=Choose models to preview",
            ]);
        }
        Pick::AiVideo => {
            cmd.args([
                "--title=Choose local video",
                "--file-filter=Video | *.mp4 *.mov *.mkv *.webm *.avi *.MP4 *.MOV",
            ]);
        }
        Pick::AiPhoto | Pick::Photo | Pick::Label => {
            cmd.arg(format!("--title={}", photo_title(kind)))
                .arg("--file-filter=Photos | *.jpg *.jpeg *.png *.webp *.JPG *.JPEG *.PNG *.WEBP");
        }
        Pick::Studio(s) | Pick::StudioDefault(s) => {
            cmd.arg(format!("--title=Locate {}", s.name()));
        }
    }
    let output = cmd.output().context("Install zenity to choose files")?;
    match output.status.code() {
        Some(0) => selection(&String::from_utf8(output.stdout)?, multiple),
        Some(1) => Ok(vec![]),
        _ => Err(anyhow!(
            "File picker unavailable. Check your zenity installation."
        )),
    }
}

#[cfg(target_os = "linux")]
fn selection(output: &str, multiple: bool) -> Result<Vec<String>> {
    let paths = output.strip_suffix('\n').unwrap_or(output);
    if !multiple {
        return Ok(vec![paths.to_owned()]);
    }
    let paths = paths.strip_prefix('/').context("Choose local files")?;
    Ok(paths.split("//").map(|path| format!("/{path}")).collect())
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn choose(kind: Pick) -> Result<Vec<String>> {
    let file = rfd::FileDialog::new();
    let file = match kind {
        Pick::ProjectLocation => file.set_title("Choose project location"),
        Pick::ModelFile => file
            .set_title("Choose models to preview")
            .add_filter("Models", &["stl", "3mf", "step", "stp"]),
        Pick::AiVideo => file
            .set_title("Choose local video")
            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi"]),
        Pick::AiPhoto | Pick::Photo | Pick::Label => file
            .set_title(photo_title(kind))
            .add_filter("Photos", &["jpg", "jpeg", "png", "webp"]),
        Pick::Studio(s) | Pick::StudioDefault(s) => file.set_title(format!("Locate {}", s.name())),
    };
    let paths = if matches!(kind, Pick::ProjectLocation) {
        file.pick_folder().into_iter().collect()
    } else if matches!(kind, Pick::AiPhoto | Pick::ModelFile) {
        file.pick_files().unwrap_or_default()
    } else {
        file.pick_file().into_iter().collect()
    };
    paths
        .into_iter()
        .map(|path| {
            path.into_os_string().into_string().map_err(|_| {
                anyhow!("The selected filename cannot be displayed. Choose a Unicode filename.")
            })
        })
        .collect()
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn selected_paths_preserve_whitespace_and_pipe_characters() -> Result<()> {
    let first = "/local/photo |\n close-up.png";
    let second = "/local/box.jpg";
    assert_eq!(
        selection(&format!("{first}/{second}\n"), true)?,
        [first, second]
    );
    assert_eq!(selection(&format!("{first}\n"), true)?, [first]);
    assert_eq!(selection(&format!("{first}\n"), false)?, [first]);
    assert!(selection("file://remote", true).is_err());
    Ok(())
}

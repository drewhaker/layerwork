//! File dialogs are only for imported assets and the optional Studio path.
//! Projects themselves always use the managed project library.
use super::*;

#[cfg(target_os = "linux")]
pub(super) fn choose(kind: Pick) -> Result<Option<String>> {
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection");
    match kind {
        Pick::ModelFile => {
            cmd.args([
                "--file-filter=Models | *.stl *.STL *.3mf *.3MF *.step *.STEP *.stp *.STP",
                "--title=Import model",
            ]);
        }
        Pick::AiVideo => {
            cmd.args([
                "--title=Choose local video",
                "--file-filter=Video | *.mp4 *.mov *.mkv *.webm *.avi *.MP4 *.MOV",
            ]);
        }
        Pick::AiPhoto | Pick::Photo | Pick::Label | Pick::MaterialTest => {
            cmd.args([
                "--title=Choose photo",
                "--file-filter=Photos | *.jpg *.jpeg *.png *.webp *.JPG *.JPEG *.PNG *.WEBP",
            ]);
        }
        Pick::Studio => {
            cmd.arg("--title=Locate Bambu Studio");
        }
    }
    cmd.output()
        .context("Install zenity to browse, or enter the path in the field")
        .and_then(|o| {
            if o.status.success() {
                Ok(Some(
                    String::from_utf8(o.stdout)?
                        .trim_end_matches('\n')
                        .to_owned(),
                ))
            } else if o.status.code() == Some(1) {
                Ok(None)
            } else {
                Err(anyhow!(
                    "File picker unavailable. Enter the path in the field."
                ))
            }
        })
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn choose(kind: Pick) -> Result<Option<String>> {
    let file = rfd::FileDialog::new();
    let file = match kind {
        Pick::ModelFile => file
            .set_title("Import model")
            .add_filter("Models", &["stl", "3mf", "step", "stp"]),
        Pick::AiVideo => file
            .set_title("Choose local video")
            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi"]),
        Pick::AiPhoto | Pick::Photo | Pick::Label | Pick::MaterialTest => file
            .set_title("Choose photo")
            .add_filter("Photos", &["jpg", "jpeg", "png", "webp"]),
        Pick::Studio => file.set_title("Locate Bambu Studio"),
    };
    file.pick_file()
        .map(|path| {
            path.into_os_string().into_string().map_err(|_| {
                anyhow!("The selected filename cannot be displayed. Choose a Unicode filename.")
            })
        })
        .transpose()
}

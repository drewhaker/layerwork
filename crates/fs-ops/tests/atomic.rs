use layerwork_fs::{
    is_plain_dir, open_regular, rename_noreplace, sync_directory, valid_windows_filename,
    EditorLock,
};
use std::{fs, io, sync::Barrier, thread};

#[test]
fn existing_empty_directories_and_regular_files_are_never_replaced() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    for is_directory in [true, false] {
        let source = t.path().join(format!("original {is_directory}"));
        let target = t.path().join(format!("occupied {is_directory}"));
        if is_directory {
            fs::create_dir(&source)?;
            fs::write(source.join("marker"), b"source")?;
            fs::create_dir(&target)?;
        } else {
            fs::write(&source, b"source")?;
            fs::write(&target, b"existing")?;
        }
        assert!(rename_noreplace(&source, &target).is_err());
        if is_directory {
            assert_eq!(fs::read(source.join("marker"))?, b"source");
            assert!(target.read_dir()?.next().is_none());
        } else {
            assert_eq!(fs::read(&source)?, b"source");
            assert_eq!(fs::read(&target)?, b"existing");
        }
    }
    Ok(())
}

#[test]
fn concurrent_publishers_leave_one_complete_winner_and_seven_untouched_stages() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let target = t.path().join("Completed 模型");
    let gate = Barrier::new(8);
    let outcomes = thread::scope(|scope| {
        let handles = (0u8..8)
            .map(|i| {
                let source = t.path().join(i.to_string());
                fs::create_dir(&source).unwrap();
                fs::write(source.join("part"), [i]).unwrap();
                let gate = &gate;
                let target = &target;
                scope.spawn(move || {
                    gate.wait();
                    let won = rename_noreplace(&source, target).is_ok();
                    if won {
                        assert!(!source.exists());
                    } else {
                        assert_eq!(fs::read(source.join("part")).unwrap(), [i]);
                    }
                    won.then_some(i)
                })
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outcomes.len(), 1);
    assert_eq!(fs::read(target.join("part"))?, outcomes);
    sync_directory(t.path())
}

#[test]
fn lock_identity_survives_a_move_and_detects_a_replacement() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let first = t.path().join("A");
    let second = t.path().join("B");
    fs::create_dir(&first)?;
    let old = first.join("editor.lock");
    let new = second.join("editor.lock");
    let held = EditorLock::acquire(&old)?;
    assert!(held.matches(&old)?);
    assert!(EditorLock::acquire(&old).is_err());
    rename_noreplace(&first, &second)?;
    assert!(held.matches(&new)?);
    assert!(EditorLock::acquire(&new).is_err());
    fs::create_dir(&first)?;
    let _other = EditorLock::acquire(&old)?;
    assert!(!held.matches(&old)?);
    drop(held);
    let _reopened = EditorLock::acquire(&new)?;
    assert!(is_plain_dir(&first));
    assert!(open_regular(&first).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn regular_file_checks_and_renames_refuse_links_including_dangling_links() -> io::Result<()> {
    use layerwork_fs::open_lock;
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir()?;
    let source = t.path().join("owned");
    fs::write(&source, b"contents")?;
    let link = t.path().join("link");
    symlink(&source, &link)?;
    assert!(open_regular(&link).is_err());
    assert!(open_lock(&link).is_err());
    assert!(rename_noreplace(&source, &link).is_err());
    fs::remove_file(&source)?;
    assert!(open_lock(&link).is_err());
    assert!(!source.exists());
    fs::create_dir(&source)?;
    assert!(!is_plain_dir(&link));
    assert!(rename_noreplace(&source, &link).is_err());
    assert!(link.is_symlink());
    Ok(())
}

#[test]
fn invalid_win32_device_and_stream_names_do_not_become_project_folders() {
    for name in [
        "Nul", "NUL.ext", "con .tag", "Lpt1.txt", "COM³", "conin$", "a:b", "a.", "a ", "a/b",
        r"a\b", "..",
    ] {
        assert!(!valid_windows_filename(name), "{name}");
    }
    for name in ["COM10", "Cones", "_Nul", "clip (2)", "模型 .stl"] {
        assert!(valid_windows_filename(name), "{name}");
    }
}

#[test]
fn another_process_cannot_take_over_the_moved_project_until_close() -> io::Result<()> {
    use std::{env, path::Path, process::Command};
    const PROBE: &str = "LAYERWORK_FS_TEST_LOCK_STATE";
    if let Some(expected) = env::var_os(PROBE) {
        let path = Path::new("editor.lock");
        assert!(path.is_file());
        let result = EditorLock::acquire(path);
        if expected == "held" {
            assert!(matches!(result, Err(err) if err.kind() == io::ErrorKind::WouldBlock));
        } else {
            assert_eq!(expected, "released");
            let _lock = result?;
        }
        return Ok(());
    }

    let tmp = tempfile::tempdir()?;
    let original = tmp.path().join("original");
    let moved = tmp.path().join("moved");
    fs::create_dir(&original)?;
    let held = EditorLock::acquire(&original.join("editor.lock"))?;
    rename_noreplace(&original, &moved)?;
    let probe = |state| -> io::Result<()> {
        let output = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "another_process_cannot_take_over_the_moved_project_until_close",
            ])
            .current_dir(&moved)
            .env(PROBE, state)
            .output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        Ok(())
    };
    probe("held")?;
    drop(held);
    probe("released")
}

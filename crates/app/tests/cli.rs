use std::process::{Command, Output};

fn run(data: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_layerwork"))
        .env("XDG_DATA_HOME", data)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn test_commands_are_grouped_and_print_history_remains_available() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let project = tmp.path().join("sample");
    let project = project.to_str().unwrap();
    let help = run(&data, &["--help"]);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("layerwork test --help"));
    for old in [
        "demo",
        "five-pins",
        "spice-demo",
        "joint-demo",
        "plates-demo",
        "color-demo",
        "tests",
        "record-test",
    ] {
        assert!(
            !text
                .lines()
                .any(|line| line.starts_with(&format!("layerwork {old} "))),
            "{old}"
        );
        let result = run(&data, &[old, project]);
        if old != "tests" && old != "record-test" {
            assert!(!result.status.success(), "{old}");
            assert!(!project_exists(project));
            assert!(!data.exists());
        }
    }
    let help = run(&data, &["test", "--help"]);
    let text = String::from_utf8(help.stdout).unwrap();
    for command in [
        "demo",
        "five-pins",
        "spice-demo",
        "joint-demo",
        "plates-demo",
        "color-demo",
        "list",
        "record",
    ] {
        assert!(
            text.contains(&format!("layerwork test {command} ")),
            "{command}"
        );
    }
    assert!(!run(&data, &["test", "bogus", project]).status.success());
    assert!(!run(&data, &["test", "demo"]).status.success());
    assert!(!project_exists(project));

    for args in [
        vec!["test", "demo", project],
        vec!["test", "five-pins", project],
        vec!["inspect", project],
        vec![
            "test", "record", project, "HEAD", "pin-1", "success", "works",
        ],
        vec!["test", "list", project, "HEAD"],
        vec!["tests", project, "HEAD"],
    ] {
        let output = run(&data, &args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if args[0] == "tests" || args.get(1) == Some(&"list") {
            assert!(String::from_utf8_lossy(&output.stdout).contains("works"));
        }
    }
    let output = run(
        &data,
        &["record-test", project, "HEAD", "pin-1", "failure", "legacy"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(&data, &["test", "list", project, "HEAD"]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("legacy"));
}

fn project_exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

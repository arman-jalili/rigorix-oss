//! #1720 — the configuration the CLI/engine loads is the one `rigorix init` writes.
//!
//! These run the compiled binary because the property spans both halves: the
//! `init` command writes `.rigorix/rigorix.toml`, and a separate process must
//! load that file through the normal startup path and apply its values.
#![allow(clippy::disallowed_types)] // #1083: test-only spawn of the binary under test

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rigorix-cli"))
}

/// Remove inherited RIGORIX configuration so the file under test is the only
/// source, and point HOME at an empty directory so the user fallback cannot win.
fn isolated(cmd: &mut Command, home: &std::path::Path) {
    let inherited: Vec<String> = std::env::vars()
        .map(|(key, _)| key)
        .filter(|key| key.starts_with("RIGORIX"))
        .collect();
    for key in inherited {
        cmd.env_remove(key);
    }
    cmd.env("HOME", home);
}

fn run(mut cmd: Command) -> std::process::Output {
    cmd.output().expect("run rigorix binary")
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn full_orchestrator_config(max_parallel_tasks: u32) -> String {
    format!(
        "[orchestrator]\nmax_parallel_tasks = {max_parallel_tasks}\nmax_retries = 3\ndefault_timeout_secs = 120\n"
    )
}

#[test]
fn init_scaffold_is_loaded_and_applied_by_the_config_command() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = tempfile::tempdir().expect("home");

    let mut init = bin();
    init.current_dir(dir.path()).args(["init"]);
    isolated(&mut init, home.path());
    let init = run(init);
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    // Make the scaffolded value distinguishable from the compiled-in default (4).
    let config_path = dir.path().join(".rigorix").join("rigorix.toml");
    let scaffold = std::fs::read_to_string(&config_path).expect("scaffolded config");
    let edited = scaffold.replacen("max_parallel_tasks = 4", "max_parallel_tasks = 7", 1);
    assert_ne!(
        scaffold, edited,
        "scaffold must carry max_parallel_tasks = 4"
    );
    std::fs::write(&config_path, edited).expect("edit scaffolded config");

    let mut validate = bin();
    validate
        .current_dir(dir.path())
        .args(["config", "validate"]);
    isolated(&mut validate, home.path());
    let validate = run(validate);
    let text = stdout(&validate);
    assert!(
        validate.status.success(),
        "config validate failed: {}",
        String::from_utf8_lossy(&validate.stderr)
    );
    assert!(
        text.contains("7 parallel tasks"),
        "the scaffolded .rigorix/rigorix.toml value must be applied: {text}"
    );

    // The resolver walks up from a subdirectory to the project config too.
    let nested = dir.path().join("nested");
    std::fs::create_dir_all(&nested).expect("nested dir");
    let mut from_nested = bin();
    from_nested
        .current_dir(&nested)
        .args(["config", "validate"]);
    isolated(&mut from_nested, home.path());
    let from_nested = run(from_nested);
    let nested_text = stdout(&from_nested);
    assert!(
        from_nested.status.success(),
        "validate from subdirectory failed: {}",
        String::from_utf8_lossy(&from_nested.stderr)
    );
    assert!(
        nested_text.contains("7 parallel tasks"),
        "the project config must be found from a subdirectory: {nested_text}"
    );
}

#[test]
fn legacy_root_rigorix_toml_is_still_loaded_when_canonical_is_absent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = tempfile::tempdir().expect("home");
    std::fs::write(dir.path().join("rigorix.toml"), full_orchestrator_config(6))
        .expect("write legacy rigorix.toml");

    let mut cmd = bin();
    cmd.current_dir(dir.path()).args(["config", "validate"]);
    isolated(&mut cmd, home.path());
    let out = run(cmd);
    let text = stdout(&out);

    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("6 parallel tasks"),
        "legacy rigorix.toml must remain a compatibility fallback: {text}"
    );
}

#[test]
fn canonical_dot_rigorix_config_wins_over_legacy_root_without_merging() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = tempfile::tempdir().expect("home");
    let rigorix = dir.path().join(".rigorix");
    std::fs::create_dir_all(&rigorix).expect("create .rigorix");
    std::fs::write(rigorix.join("rigorix.toml"), full_orchestrator_config(7))
        .expect("write canonical rigorix.toml");
    std::fs::write(dir.path().join("rigorix.toml"), full_orchestrator_config(9))
        .expect("write legacy rigorix.toml");

    let mut cmd = bin();
    cmd.current_dir(dir.path()).args(["config", "validate"]);
    isolated(&mut cmd, home.path());
    let out = run(cmd);
    let text = stdout(&out);

    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("7 parallel tasks"),
        "canonical .rigorix/rigorix.toml must win outright: {text}"
    );
    assert!(
        !text.contains("9 parallel tasks"),
        "legacy root config must not merge into canonical: {text}"
    );
}

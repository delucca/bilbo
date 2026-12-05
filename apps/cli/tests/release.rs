const DIST: &str = include_str!("../../../dist-workspace.toml");
const TOOLCHAIN: &str = include_str!("../../../rust-toolchain.toml");
const MODULE: &str = include_str!("../../../MODULE.bazel");
const WORKFLOW: &str = include_str!("../../../.github/workflows/release.yml");
const CI: &str = include_str!("../../../.github/workflows/ci.yml");
const WIKI: &str = include_str!("../../../.github/workflows/wiki.yml");
const AUDIT: &str = include_str!("../../../.github/workflows/audit.yml");
const CARGO: &str = include_str!("../../../Cargo.toml");
const VERSION_BZL: &str = include_str!("../../../tools/bazel/version.bzl");

fn quoted_after<'a>(text: &'a str, key: &str) -> &'a str {
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with(key))
        .unwrap_or_else(|| panic!("no line starts with {key}"));
    let start = line.find('"').expect("an opening quote") + 1;
    let end = start + line[start..].find('"').expect("a closing quote");
    &line[start..end]
}

#[test]
fn every_action_of_every_workflow_is_a_commit() {
    for (name, workflow) in [
        ("release.yml", WORKFLOW),
        ("ci.yml", CI),
        ("wiki.yml", WIKI),
        ("audit.yml", AUDIT),
    ] {
        let mut seen = 0;
        for line in workflow.lines().filter(|line| line.contains("uses:")) {
            let (_, pin) = line
                .split_once('@')
                .unwrap_or_else(|| panic!("{name}: no pin: {line}"));
            let pin = pin.split_whitespace().next().expect("a pin");
            assert!(
                pin.len() == 40 && pin.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "{name}: {line}"
            );
            seen += 1;
        }
        assert!(seen > 0, "{name} uses no action");
    }
}

#[test]
fn the_workflow_installs_the_dist_the_workspace_names() {
    let version = quoted_after(DIST, "cargo-dist-version");
    assert!(
        WORKFLOW.contains(&format!("cargo-dist/releases/download/v{version}/")),
        "release.yml names another dist than dist-workspace.toml: {version}"
    );
}

#[test]
fn the_toolchain_file_names_the_version_bazel_pins() {
    assert_eq!(
        quoted_after(TOOLCHAIN, "channel"),
        quoted_after(MODULE, "versions")
    );
}

#[test]
fn the_version_bazel_builds_is_the_workspaces() {
    let workspace = CARGO
        .split("[workspace.package]")
        .nth(1)
        .expect("a [workspace.package] table");
    assert_eq!(
        quoted_after(VERSION_BZL, "BILBO_VERSION"),
        quoted_after(workspace, "version")
    );
}

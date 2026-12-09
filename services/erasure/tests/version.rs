use std::process::Command;

// verifies: REQ-RELEASE-TY1R.S6 (the binary prints the workspace version, which the release ties to the tag)
#[test]
fn version_flag_prints_the_workspace_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_kurzhaar-erase"))
        .arg("--version")
        .output()
        .expect("run the binary");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("kurzhaar-erase {}\n", env!("CARGO_PKG_VERSION"))
    );
}

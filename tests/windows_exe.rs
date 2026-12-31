//! What Windows shows about photosort.exe before it runs.
use std::process::Command;

#[test]
fn windows_shows_the_apps_name_and_version() {
    let details = "$v = (Get-Item -LiteralPath $env:EXE).VersionInfo; \
        $v.ProductName, $v.FileDescription, $v.ProductVersion, $v.FileVersion -join '|'";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", details])
        .env("EXE", env!("CARGO_BIN_EXE_photosort"))
        .output()
        .unwrap();
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("PhotoSort|PhotoSort|{version}|{version}"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

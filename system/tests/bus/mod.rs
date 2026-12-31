use std::process::Command;
use std::sync::mpsc::Receiver;
use std::time::Duration;

const BUS: &str = r#"<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"#;

/// The test's bus stands for the system's too.
const BOTH: &str = r#"export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; exec "$0" "$@""#;

pub fn next<T>(from: &Receiver<T>) -> T {
    from.recv_timeout(Duration::from_secs(10)).unwrap()
}

/// Runs an ignored test of the same file, with a bus that has nothing but the test.
pub fn alone(test: &str, change: impl FnOnce(&mut Command)) {
    let folder = tempfile::tempdir().unwrap();
    let config = folder.path().join("bus.conf");
    std::fs::write(&config, BUS).unwrap();
    let mut run = Command::new("dbus-run-session");
    run.arg(format!("--config-file={}", config.display()))
        .args(["--", "sh", "-c", BOTH])
        .arg(std::env::current_exe().unwrap())
        .args([test, "--exact", "--ignored", "--nocapture"]);
    change(&mut run);
    assert!(run.status().unwrap().success(), "{test}");
}

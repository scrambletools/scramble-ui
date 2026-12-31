#![cfg(all(unix, feature = "process"))]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn say(what: &str) {
    println!("\nsaid {what}");
}

#[test]
#[ignore = "the program that the test below starts"]
fn program() {
    scramble_system::process::on_end(|| say("goodbye")).unwrap();
    say("ready");
    std::thread::sleep(Duration::from_secs(30));
}

fn end(program: &Child, signal: &str) {
    let id = program.id().to_string();
    let sent = Command::new("kill").args([signal, &id]).status().unwrap();
    assert!(sent.success());
}

#[test]
fn it_says_goodbye_and_ends_when_told_again() {
    let mut program = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "program", "--nocapture"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let said = BufReader::new(program.stdout.take().unwrap()).lines();
    let mut said = said.filter_map(|line| Some(line.ok()?.strip_prefix("said ")?.to_owned()));
    assert_eq!(said.next().as_deref(), Some("ready"));
    end(&program, "-HUP");
    assert_eq!(said.next().as_deref(), Some("goodbye"));
    assert_eq!(program.try_wait().unwrap(), None);
    end(&program, "-TERM");
    assert_eq!(program.wait().unwrap().code(), Some(128 + 15));
}

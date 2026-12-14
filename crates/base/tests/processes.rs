//! Ending a process: only while it is still the one that was shown.
#![cfg(unix)]

use base::{EndRefusal, end_process, list_processes};

#[test]
fn a_process_is_ended_only_while_it_is_the_same_one() {
    let mut child = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .expect("child");
    let pid = child.id();
    let shown = list_processes()
        .expect("processes")
        .into_iter()
        .find(|process| process.pid == pid)
        .expect("child listed");
    assert_eq!(
        end_process(pid, shown.start_time + 1, &shown.name),
        Err(EndRefusal::NotTheSame)
    );
    assert_eq!(
        end_process(pid, shown.start_time, "other"),
        Err(EndRefusal::NotTheSame)
    );
    assert_eq!(end_process(pid, shown.start_time, &shown.name), Ok(()));
    let status = child.wait().expect("wait");
    assert!(!status.success());
}

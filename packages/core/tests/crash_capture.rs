use astral_core::diagnostics::crash_capture::{frame_line, header, install};
use astral_core::diagnostics::exit_record::{EXIT_CRASHED, EXIT_ENDED, file, parse_crash, take};

fn scratch(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("astral-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn crash_record_round_trips() {
    let mut text = String::from_utf8(header(1_700_000_000, libc::SIGSEGV, 0x10).bytes().to_vec()).unwrap();
    text.push_str(std::str::from_utf8(frame_line(0, 0x1_2345, Some((b"libdiscord.so", 0x1_0000))).bytes()).unwrap());
    text.push_str(std::str::from_utf8(frame_line(11, 0xdead, None).bytes()).unwrap());
    let crash = parse_crash(&text).unwrap();
    assert_eq!(crash.time, 1_700_000_000);
    assert_eq!(crash.signal, i64::from(libc::SIGSEGV));
    assert_eq!(crash.description, "SIGSEGV at 0x10");
    assert_eq!(crash.trace, "#00 libdiscord.so+0x2345\n#11 0xdead");
    assert!(parse_crash("ended").is_none());
}

#[test]
fn exit_record_reports_crash_and_clean_end() {
    let root = scratch("exit-record");
    std::fs::write(file(&root), "ended").unwrap();
    let ended = take(&root);
    assert_eq!(ended.kind, EXIT_ENDED);
    assert!(ended.crash.is_none());
    assert!(!file(&root).exists());
    std::fs::write(file(&root), "crashed\n5\n11\nSIGSEGV at 0x0\n#00 0x1").unwrap();
    let crashed = take(&root);
    assert_eq!(crashed.kind, EXIT_CRASHED);
    assert_eq!(crashed.crash.unwrap().trace, "#00 0x1");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn segfault_writes_the_exit_record() {
    let root = scratch("crash-capture");
    let child = unsafe { libc::fork() };
    assert!(child >= 0);
    if child == 0 {
        install(&root);
        let value = unsafe { std::ptr::dangling::<u64>().read_volatile() };
        std::process::exit(i32::from(value == 0));
    }
    let mut status = 0;
    assert_eq!(unsafe { libc::waitpid(child, &raw mut status, 0) }, child);
    assert!(libc::WIFSIGNALED(status));
    assert!([libc::SIGSEGV, libc::SIGBUS].contains(&libc::WTERMSIG(status)));
    let previous = take(&root);
    assert_eq!(previous.kind, EXIT_CRASHED);
    let crash = previous.crash.unwrap();
    assert!(crash.description.ends_with(" at 0x8"), "{}", crash.description);
    assert!(crash.trace.starts_with("#00 "), "{}", crash.trace);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn sent_signal_still_ends_the_process() {
    let root = scratch("crash-capture-sent");
    let child = unsafe { libc::fork() };
    assert!(child >= 0);
    if child == 0 {
        unsafe { libc::signal(libc::SIGSEGV, libc::SIG_DFL) };
        install(&root);
        unsafe { libc::kill(libc::getpid(), libc::SIGSEGV) };
        std::thread::sleep(std::time::Duration::from_secs(2));
        std::process::exit(0);
    }
    let mut status = 0;
    assert_eq!(unsafe { libc::waitpid(child, &raw mut status, 0) }, child);
    assert!(libc::WIFSIGNALED(status));
    assert_eq!(libc::WTERMSIG(status), libc::SIGSEGV);
    assert!(take(&root).crash.is_some());
    std::fs::remove_dir_all(root).unwrap();
}

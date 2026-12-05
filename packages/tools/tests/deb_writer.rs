use astral_tools::apt_repo::control;
use astral_tools::deb_writer::{Entry, deb, with_prefix};

fn file(path: &str, contents: &[u8]) -> Entry {
    Entry {
        path: path.into(),
        contents: Some(contents.to_vec()),
        executable: false,
    }
}

#[test]
fn a_written_deb_reads_back_its_control() {
    let control_text = "Package: app.astral.ios\nVersion: 1.2.3\n";
    let data = with_prefix("var/jb", vec![file("usr/lib/astral/a.txt", b"hello")]);
    let bytes = deb(&[file("control", control_text.as_bytes())], &data, 1).expect("deb");
    assert!(bytes.starts_with(b"!<arch>\ndebian-binary   "));
    assert_eq!(control(&bytes).expect("control"), control_text.trim_end());
}

#[test]
fn prefixes_add_each_parent_directory_first() {
    let entries = with_prefix("var/jb", vec![file("a", b"x")]);
    let paths: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
    assert_eq!(paths, ["var", "var/jb", "var/jb/a"]);
    assert!(entries[0].contents.is_none());
}

#[test]
fn long_paths_split_into_the_ustar_prefix() {
    let long = format!("{}/{}", "d".repeat(120), "f".repeat(60));
    assert!(deb(&[], &[file(&long, b"x")], 1).is_ok());
    assert!(deb(&[], &[file(&"x".repeat(300), b"x")], 1).is_err());
}

use std::time::{Duration, SystemTime};

use astral_tools::theos_prune::prune;

use crate::support;

fn object(folder: &std::path::Path, name: &str, age_hours: u64) {
    let path = folder.join(name);
    std::fs::write(&path, b"object").expect("write");
    let modified = SystemTime::now() - Duration::from_secs(age_hours * 3600);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(modified))
        .expect("touch");
}

#[test]
fn keeps_the_newest_three_builds_per_source() {
    let theos = support::temporary("theos-prune");
    let folder = theos.0.join("obj/arm64/sources");
    std::fs::create_dir_all(&folder).expect("folder");
    for (index, hash) in ["0000000a", "0000000b", "0000000c", "0000000d", "0000000e"]
        .iter()
        .enumerate()
    {
        object(&folder, &format!("Toasts.m.{hash}.o"), index as u64);
        object(&folder, &format!("Toasts.m.{hash}.Td"), index as u64);
    }
    object(&folder, "Other.mm.12345678.o", 100);
    object(&folder, "notes.txt", 100);
    let (removed, _) = prune(&theos.0);
    assert_eq!(removed, 4);
    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .expect("read")
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "Other.mm.12345678.o",
            "Toasts.m.0000000a.Td",
            "Toasts.m.0000000a.o",
            "Toasts.m.0000000b.Td",
            "Toasts.m.0000000b.o",
            "Toasts.m.0000000c.Td",
            "Toasts.m.0000000c.o",
            "notes.txt",
        ]
    );
}

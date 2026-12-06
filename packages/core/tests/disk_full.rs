use astral_core::diagnostics::disk_full::{LOW_STORAGE_BYTES, free_bytes, has_room, is_low};

#[test]
fn storage_below_the_threshold_is_low() {
    assert!(is_low(Some(LOW_STORAGE_BYTES - 1)));
    assert!(!is_low(Some(LOW_STORAGE_BYTES)));
    assert!(!is_low(None));
}

#[test]
fn free_space_is_read_for_a_real_directory() {
    let directory = std::env::temp_dir();
    assert!(free_bytes(&directory).is_some_and(|free| free > 0));
    assert!(free_bytes(std::path::Path::new("/no/such/astral/directory")).is_none());
    assert_eq!(has_room(&directory, 0), !is_low(free_bytes(&directory)));
}

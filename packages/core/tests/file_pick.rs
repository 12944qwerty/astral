use astral_core::app::{FILE_PICK_LIMIT, FILE_TOO_LARGE, read_picked_file};

#[test]
fn reads_files_up_to_the_limit() {
    let small = vec![7u8; 32];
    assert_eq!(read_picked_file(small.as_slice()), Ok(small.clone()));
    let exact = vec![1u8; FILE_PICK_LIMIT];
    assert_eq!(read_picked_file(exact.as_slice()).map(|bytes| bytes.len()), Ok(FILE_PICK_LIMIT));
    let large = vec![1u8; FILE_PICK_LIMIT + 1];
    assert_eq!(read_picked_file(large.as_slice()), Err(FILE_TOO_LARGE));
}

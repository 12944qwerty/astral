use astral_tools::lint::check_pluto;

#[test]
fn type_hint_mismatches_fail_the_pluto_check() {
    let directory = std::env::temp_dir().join(format!("astral-pluto-hints-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("scratch");
    let typed = directory.join("typed.lua");
    let mismatched = directory.join("mismatched.lua");
    std::fs::write(&typed, "local count: number = 3\nreturn count\n").expect("typed");
    std::fs::write(
        &mismatched,
        "local function twice(value: number): number\n\treturn value * 2\nend\nreturn twice(\"x\")\n",
    )
    .expect("mismatched");
    assert!(check_pluto(&[typed.to_string_lossy().into_owned()]).is_ok());
    let report = check_pluto(&[mismatched.to_string_lossy().into_owned()]).expect_err("mismatch");
    assert!(report.contains("type-mismatch"), "{report}");
    let _ = std::fs::remove_dir_all(directory);
}

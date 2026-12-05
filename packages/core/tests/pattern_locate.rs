use astral_core::diagnostics::locate::{
    AstralImageView, HOST_CALL_WRAPPER, OPS_ARRIVED_PROLOGUE, PATTERNS, astral_locate_function_referencing, astral_locate_host_call,
    pattern_sites_in, unique_pattern_site,
};

#[test]
fn every_pattern_finds_its_seam_once() {
    let Ok(path) = std::env::var("ASTRAL_PHOENIX_BINARY") else {
        return;
    };
    let bytes = std::fs::read(&path).expect("read phoenix binary");
    let view = AstralImageView {
        image: bytes.as_ptr(),
        length: bytes.len(),
        slide: 0,
        file: 1,
    };
    for pattern in PATTERNS {
        assert_eq!(pattern_sites_in(&view, pattern).len(), 1, "{} must match once", pattern.name);
    }
    let ops_arrived = unsafe { astral_locate_function_referencing(&view, c"ops batch dropped".as_ptr()) };
    assert_eq!(unique_pattern_site(&view, &OPS_ARRIVED_PROLOGUE), ops_arrived);
    let host_call = unsafe { astral_locate_host_call(&view, ops_arrived) };
    assert_eq!(unique_pattern_site(&view, &HOST_CALL_WRAPPER), host_call);
}

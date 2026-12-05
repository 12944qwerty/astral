use core::ffi::{CStr, c_int, c_void};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use astral_core::diagnostics::locate::{AstralImageView, astral_locate_phoenix_access_gate};
use astral_core::diagnostics::phoenix_gate::MAX_EVALUATORS;
use serde_json::{Value, json};

use crate::text::AstralOwned;

const PHOENIX_IMAGE: &str = "/PhoenixFatClient.framework/PhoenixFatClient";
const RETURN_TRUE: [u8; 8] = [0x20, 0x00, 0x80, 0x52, 0xC0, 0x03, 0x5F, 0xD6];
const PROTECT_READ: c_int = 0x01;
const PROTECT_WRITE: c_int = 0x02;
const PROTECT_EXECUTE: c_int = 0x04;
const PROTECT_COPY: c_int = 0x10;
const KERN_SUCCESS: c_int = 0;

static ATTEMPTED: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<Option<Value>> = Mutex::new(None);

unsafe extern "C" {
    static mach_task_self_: libc::mach_port_t;
    fn _dyld_register_func_for_add_image(callback: extern "C" fn(*const c_void, isize));
    fn vm_protect(
        task: libc::mach_port_t,
        address: usize,
        size: usize,
        set_maximum: c_int,
        protection: c_int,
    ) -> c_int;
    fn sys_icache_invalidate(start: *mut c_void, length: usize);
}

fn page_size() -> usize {
    unsafe { libc::vm_page_size }
}

fn page_of(address: usize) -> usize {
    address & !(page_size() - 1)
}

fn protect(page: usize, protection: c_int) -> c_int {
    unsafe { vm_protect(mach_task_self_, page, page_size(), 0, protection) }
}

fn record(status: Value) {
    if let Ok(mut slot) = STATUS.lock() {
        *slot = Some(status);
    }
}

fn evaluators(image: *const c_void) -> Vec<u64> {
    let view = AstralImageView {
        image: image.cast(),
        length: 0,
        slide: 0,
        file: 0,
    };
    let mut found = [0u64; MAX_EVALUATORS];
    let count = unsafe {
        astral_locate_phoenix_access_gate(&raw const view, found.as_mut_ptr(), found.len())
    };
    found[..count].to_vec()
}

fn already_patched(entry: usize) -> bool {
    let current = unsafe { core::slice::from_raw_parts(entry as *const u8, RETURN_TRUE.len()) };
    current == RETURN_TRUE
}

fn unlock(image: *const c_void) -> Value {
    let offsets = evaluators(image);
    if offsets.is_empty() {
        return json!({"applied": false, "evaluators": 0, "skipped": "gate-not-validated"});
    }
    let entries: Vec<usize> = offsets
        .iter()
        .map(|offset| image as usize + *offset as usize)
        .collect();
    let pending: Vec<usize> = entries
        .iter()
        .copied()
        .filter(|entry| !already_patched(*entry))
        .collect();
    let pages: BTreeSet<usize> = pending
        .iter()
        .flat_map(|entry| [page_of(*entry), page_of(entry + RETURN_TRUE.len() - 1)])
        .collect();
    let mut diagnostics: Vec<Value> = offsets
        .iter()
        .zip(&entries)
        .map(|(offset, entry)| json!({"offset": offset, "already": !pending.contains(entry)}))
        .collect();
    let mut writable = Vec::new();
    for page in &pages {
        let result = protect(*page, PROTECT_READ | PROTECT_WRITE | PROTECT_COPY);
        if result != KERN_SUCCESS {
            for prior in &writable {
                protect(*prior, PROTECT_READ | PROTECT_EXECUTE);
            }
            return json!({"applied": false, "evaluators": offsets.len(), "skipped": "patch-refused", "protect": result, "diagnostics": diagnostics});
        }
        writable.push(*page);
    }
    for (entry, diagnostic) in entries.iter().zip(&mut diagnostics) {
        if !pending.contains(entry) {
            continue;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(
                RETURN_TRUE.as_ptr(),
                *entry as *mut u8,
                RETURN_TRUE.len(),
            )
        };
        diagnostic["patched"] = json!(true);
    }
    let restored = writable
        .iter()
        .all(|page| protect(*page, PROTECT_READ | PROTECT_EXECUTE) == KERN_SUCCESS);
    for entry in &entries {
        unsafe { sys_icache_invalidate(*entry as *mut c_void, RETURN_TRUE.len()) };
    }
    let patched = if restored { offsets.len() } else { 0 };
    let mut status = json!({"applied": restored, "evaluators": offsets.len(), "patched": patched, "diagnostics": diagnostics});
    if !restored {
        status["skipped"] = json!("execute-protection-refused");
    }
    status
}

fn is_phoenix(image: *const c_void) -> bool {
    let mut info: libc::Dl_info = unsafe { core::mem::zeroed() };
    if unsafe { libc::dladdr(image, &raw mut info) } == 0 || info.dli_fname.is_null() {
        return false;
    }
    unsafe { CStr::from_ptr(info.dli_fname) }
        .to_string_lossy()
        .contains(PHOENIX_IMAGE)
}

extern "C" fn image_loaded(image: *const c_void, _: isize) {
    if ATTEMPTED.load(Ordering::Acquire)
        || !is_phoenix(image)
        || ATTEMPTED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    record(unlock(image));
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_arm_phoenix_access() {
    record(json!({"applied": false, "skipped": "awaiting-phoenix-image"}));
    unsafe { _dyld_register_func_for_add_image(image_loaded) };
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_phoenix_access_status() -> AstralOwned {
    let status = STATUS
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| json!({}));
    AstralOwned::text(status.to_string())
}

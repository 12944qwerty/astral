use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const CHUNK: usize = 1 << 20;
const MAX_SLOTS: usize = 8;
const WORD: usize = size_of::<u64>();
const KERN_SUCCESS: i32 = 0;
const VM_PROT_READ: i32 = 1;
const VM_PROT_WRITE: i32 = 2;
const VM_MEMORY_MALLOC: u32 = 1;
const VM_MEMORY_MALLOC_SMALL: u32 = 2;
const VM_MEMORY_MALLOC_TINY: u32 = 7;
const VM_MEMORY_MALLOC_NANO: u32 = 11;
const VM_MEMORY_MALLOC_MEDIUM: u32 = 12;
const VM_MEMORY_APPLICATION_SPECIFIC_1: i32 = 240;
const SUBMAP_INFO_COUNT: u32 = (size_of::<SubmapInfo>() / size_of::<u32>()) as u32;

#[repr(C, packed(4))]
#[derive(Default)]
struct SubmapInfo {
    protection: i32,
    max_protection: i32,
    inheritance: u32,
    offset: u64,
    user_tag: u32,
    pages_resident: u32,
    pages_shared_now_private: u32,
    pages_swapped_out: u32,
    pages_dirtied: u32,
    ref_count: u32,
    shadow_depth: u16,
    external_pager: u8,
    share_mode: u8,
    is_submap: i32,
    behavior: i32,
    object_id: u32,
    user_wired_count: u16,
    flags: u16,
    pages_reusable: u32,
    object_id_full: u64,
    pages_wired: u32,
    wire_tag: u16,
    padding: u16,
}

unsafe extern "C" {
    static mach_task_self_: u32;
    fn vm_region_recurse_64(
        task: u32,
        address: *mut usize,
        size: *mut usize,
        depth: *mut u32,
        info: *mut SubmapInfo,
        count: *mut u32,
    ) -> i32;
    fn vm_read_overwrite(
        task: u32,
        address: usize,
        size: usize,
        data: usize,
        copied: *mut usize,
    ) -> i32;
}

pub struct HostCallImage {
    pub text_start: usize,
    pub text_end: usize,
    pub call: usize,
}

struct Slot {
    address: usize,
    context: u64,
}

type SlotMatcher = fn(&HostCallImage, &[u64], usize) -> bool;

static LAST_TAG: AtomicU32 = AtomicU32::new(0);

pub fn last_tag() -> u32 {
    LAST_TAG.load(Ordering::Relaxed)
}

fn is_record_heap_tag(tag: u32) -> bool {
    tag == VM_MEMORY_MALLOC_SMALL
}

fn is_heap_tag(tag: u32) -> bool {
    matches!(
        tag,
        VM_MEMORY_MALLOC
            | VM_MEMORY_MALLOC_SMALL
            | VM_MEMORY_MALLOC_TINY
            | VM_MEMORY_MALLOC_NANO
            | VM_MEMORY_MALLOC_MEDIUM
    )
}

fn is_record(image: &HostCallImage, words: &[u64], index: usize) -> bool {
    let call = image.call as u64;
    if index == 0 || index + 1 >= words.len() || words[index] != call {
        return false;
    }
    let drop = words[index + 1];
    words[index - 1] != 0
        && drop != call
        && drop >= image.text_start as u64
        && drop < image.text_end as u64
}

fn is_vtable_reference(image: &HostCallImage, words: &[u64], index: usize) -> bool {
    index > 0 && index < words.len() && words[index] == image.call as u64 && words[index - 1] != 0
}

fn task() -> u32 {
    unsafe { mach_task_self_ }
}

fn read_chunk(address: usize, buffer: &mut [u64]) -> Option<usize> {
    let mut copied = 0;
    let status = unsafe {
        vm_read_overwrite(
            task(),
            address,
            buffer.len() * WORD,
            buffer.as_mut_ptr() as usize,
            &mut copied,
        )
    };
    (status == KERN_SUCCESS).then_some(copied / WORD)
}

fn scan_region(
    image: &HostCallImage,
    matches: SlotMatcher,
    region: (usize, usize, u32),
    buffer: &mut [u64],
    slots: &mut Vec<Slot>,
) -> bool {
    let (address, size, tag) = region;
    for offset in (0..size).step_by(CHUNK) {
        let wanted = (size - offset).min(CHUNK) / WORD;
        let Some(count) = read_chunk(address + offset, &mut buffer[..wanted]) else {
            continue;
        };
        let words = &buffer[..count];
        for index in 1..count.saturating_sub(1) {
            if !matches(image, words, index) {
                continue;
            }
            if slots.len() == MAX_SLOTS {
                return false;
            }
            LAST_TAG.store(tag, Ordering::Relaxed);
            slots.push(Slot {
                address: address + offset + index * WORD,
                context: words[index - 1],
            });
        }
    }
    true
}

fn find_slots(
    image: &HostCallImage,
    matches: SlotMatcher,
    buffer: &mut [u64],
    full_scan: bool,
) -> Vec<Slot> {
    let mut slots = Vec::new();
    let mut address = 0usize;
    let mut depth = 0u32;
    loop {
        let mut size = 0usize;
        let mut info = SubmapInfo::default();
        let mut count = SUBMAP_INFO_COUNT;
        let status = unsafe {
            vm_region_recurse_64(
                task(),
                &mut address,
                &mut size,
                &mut depth,
                &mut info,
                &mut count,
            )
        };
        if status != KERN_SUCCESS {
            break;
        }
        if info.is_submap != 0 {
            depth += 1;
            continue;
        }
        let protection = info.protection;
        let tag = info.user_tag;
        let read_write = VM_PROT_READ | VM_PROT_WRITE;
        let heap = if full_scan {
            is_heap_tag(tag)
        } else {
            is_record_heap_tag(tag)
        };
        if protection & read_write == read_write
            && heap
            && !scan_region(image, matches, (address, size, tag), buffer, &mut slots)
        {
            return Vec::new();
        }
        address += size;
    }
    slots
}

fn scratch() -> Option<&'static mut [u64]> {
    let mapping = unsafe {
        libc::mmap(
            core::ptr::null_mut(),
            CHUNK,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            VM_MEMORY_APPLICATION_SPECIFIC_1 << 24,
            0,
        )
    };
    (mapping != libc::MAP_FAILED)
        .then(|| unsafe { core::slice::from_raw_parts_mut(mapping.cast::<u64>(), CHUNK / WORD) })
}

fn swap_slots(
    image: &HostCallImage,
    matches: SlotMatcher,
    replacement: u64,
    full_scan: bool,
) -> Option<(usize, *mut c_void)> {
    let buffer = scratch()?;
    let slots = find_slots(image, matches, buffer, full_scan);
    unsafe { libc::munmap(buffer.as_mut_ptr().cast(), CHUNK) };
    for slot in &slots {
        let word = unsafe { AtomicU64::from_ptr(slot.address as *mut u64) };
        let _ = word.compare_exchange(
            image.call as u64,
            replacement,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
    let context = slots.last()?.context as usize as *mut c_void;
    Some((slots.len(), context))
}

pub fn swap_host_call(
    image: &HostCallImage,
    replacement: usize,
    full_scan: bool,
) -> Option<(usize, *mut c_void)> {
    swap_slots(image, is_record, replacement as u64, full_scan)
}

pub fn swap_host_vtable(
    vtable: usize,
    replacement: usize,
    full_scan: bool,
) -> Option<(usize, *mut c_void)> {
    let target = HostCallImage {
        text_start: 0,
        text_end: 0,
        call: vtable,
    };
    swap_slots(&target, is_vtable_reference, replacement as u64, full_scan)
}

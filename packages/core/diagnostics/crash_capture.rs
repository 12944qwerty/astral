use core::ffi::{c_int, c_void};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::exit_record;

pub const CRASHED: &str = "crashed";
pub const MAX_FRAMES: usize = 32;
const RECORD_BYTES: usize = 256;
const LINE_BYTES: usize = 160;
const ALTERNATE_STACK_BYTES: usize = 64 * 1024;
const MAX_FRAME_SPAN: u64 = 1 << 20;
const SYMBOLIZE_SECONDS: u32 = 2;
const SIGNALS: [(c_int, &str); 6] = [
    (libc::SIGSEGV, "SIGSEGV"),
    (libc::SIGBUS, "SIGBUS"),
    (libc::SIGILL, "SIGILL"),
    (libc::SIGFPE, "SIGFPE"),
    (libc::SIGTRAP, "SIGTRAP"),
    (libc::SIGABRT, "SIGABRT"),
];

static RECORD_PATH: OnceLock<CString> = OnceLock::new();
static PREVIOUS: OnceLock<Vec<(c_int, libc::sigaction)>> = OnceLock::new();
static HANDLING: AtomicBool = AtomicBool::new(false);

pub struct Line<const SIZE: usize> {
    bytes: [u8; SIZE],
    length: usize,
}

impl<const SIZE: usize> Line<SIZE> {
    pub const fn new() -> Self {
        Self {
            bytes: [0; SIZE],
            length: 0,
        }
    }

    pub fn push(&mut self, text: &[u8]) -> &mut Self {
        let room = SIZE - self.length;
        let taken = text.len().min(room);
        self.bytes[self.length..self.length + taken].copy_from_slice(&text[..taken]);
        self.length += taken;
        self
    }

    pub fn decimal(&mut self, value: u64) -> &mut Self {
        let mut digits = [0u8; 20];
        let mut index = digits.len();
        let mut rest = value;
        loop {
            index -= 1;
            digits[index] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        self.push(&digits[index..])
    }

    pub fn hex(&mut self, value: u64) -> &mut Self {
        let mut digits = [0u8; 16];
        let mut index = digits.len();
        let mut rest = value;
        loop {
            index -= 1;
            digits[index] = b"0123456789abcdef"[(rest & 0xF) as usize];
            rest >>= 4;
            if rest == 0 {
                break;
            }
        }
        self.push(b"0x").push(&digits[index..])
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl<const SIZE: usize> Default for Line<SIZE> {
    fn default() -> Self {
        Self::new()
    }
}

pub fn signal_name(signal: c_int) -> &'static str {
    SIGNALS
        .iter()
        .find(|(number, _)| *number == signal)
        .map_or("signal", |(_, name)| name)
}

pub fn header(time: u64, signal: c_int, fault: u64) -> Line<RECORD_BYTES> {
    let mut line = Line::new();
    line.push(CRASHED.as_bytes()).push(b"\n").decimal(time).push(b"\n");
    line.decimal(u64::try_from(signal).unwrap_or(0)).push(b"\n");
    line.push(signal_name(signal).as_bytes()).push(b" at ").hex(fault).push(b"\n");
    line
}

pub fn frame_line(index: usize, address: u64, image: Option<(&[u8], u64)>) -> Line<LINE_BYTES> {
    let mut line = Line::new();
    line.push(b"#");
    if index < 10 {
        line.push(b"0");
    }
    line.decimal(index as u64).push(b" ");
    match image {
        Some((name, base)) => line.push(name).push(b"+").hex(address.wrapping_sub(base)),
        None => line.hex(address),
    };
    line.push(b"\n");
    line
}

#[cfg(target_arch = "aarch64")]
fn strip_pointer_authentication(address: u64) -> u64 {
    let mut value = address;
    unsafe {
        core::arch::asm!(
            "mov x30, {value}",
            "xpaclri",
            "mov {value}, x30",
            value = inout(reg) value,
            out("x30") _,
        );
    }
    value
}

#[cfg(not(target_arch = "aarch64"))]
fn strip_pointer_authentication(address: u64) -> u64 {
    address
}

#[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
fn registers(context: *mut c_void) -> (u64, u64) {
    #[repr(C)]
    struct ThreadState {
        general: [u64; 29],
        frame: u64,
        link: u64,
        stack: u64,
        program: u64,
        status: u32,
        flags: u32,
    }
    #[repr(C)]
    struct MachineContext {
        exception: [u64; 2],
        thread: ThreadState,
    }
    #[repr(C)]
    struct UserContext {
        on_stack: c_int,
        mask: u32,
        stack: libc::stack_t,
        link: *mut c_void,
        machine_size: usize,
        machine: *const MachineContext,
    }
    let context = context.cast::<UserContext>();
    if context.is_null() {
        return (0, 0);
    }
    let machine = unsafe { (*context).machine };
    if machine.is_null() {
        return (0, 0);
    }
    let thread = unsafe { &(*machine).thread };
    (strip_pointer_authentication(thread.program), thread.frame)
}

#[cfg(all(any(target_os = "android", target_os = "linux"), target_arch = "aarch64"))]
fn registers(context: *mut c_void) -> (u64, u64) {
    let context = context.cast::<libc::ucontext_t>();
    if context.is_null() {
        return (0, 0);
    }
    let machine = unsafe { &(*context).uc_mcontext };
    (machine.pc, machine.regs[29])
}

#[cfg(all(any(target_os = "android", target_os = "linux"), target_arch = "x86_64"))]
fn registers(context: *mut c_void) -> (u64, u64) {
    let context = context.cast::<libc::ucontext_t>();
    if context.is_null() {
        return (0, 0);
    }
    let general = unsafe { &(*context).uc_mcontext.gregs };
    let program = general[libc::REG_RIP as usize].cast_unsigned();
    let frame = general[libc::REG_RBP as usize].cast_unsigned();
    (program, frame)
}

#[cfg(not(any(
    target_arch = "aarch64",
    all(any(target_os = "android", target_os = "linux"), target_arch = "x86_64")
)))]
fn registers(_: *mut c_void) -> (u64, u64) {
    (0, 0)
}

fn walk(program: u64, frame: u64, frames: &mut [u64; MAX_FRAMES]) -> usize {
    if program == 0 {
        return 0;
    }
    frames[0] = program;
    let mut count = 1;
    let mut current = frame;
    while count < MAX_FRAMES && current != 0 && current.is_multiple_of(8) {
        let record = current as *const u64;
        let next = unsafe { record.read_volatile() };
        let link = strip_pointer_authentication(unsafe { record.add(1).read_volatile() });
        if link == 0 {
            break;
        }
        frames[count] = link;
        count += 1;
        if next <= current || next - current > MAX_FRAME_SPAN {
            break;
        }
        current = next;
    }
    count
}

fn image_of(address: u64) -> Option<(&'static [u8], u64)> {
    let mut info: libc::Dl_info = unsafe { core::mem::zeroed() };
    if unsafe { libc::dladdr(address as *const c_void, &raw mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    let path = unsafe { core::ffi::CStr::from_ptr(info.dli_fname) }.to_bytes();
    let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or(path);
    Some((name, info.dli_fbase as u64))
}

#[cfg(target_vendor = "apple")]
fn fault_address(info: *mut libc::siginfo_t) -> u64 {
    if info.is_null() { 0 } else { unsafe { (*info).si_addr as u64 } }
}

#[cfg(not(target_vendor = "apple"))]
fn fault_address(info: *mut libc::siginfo_t) -> u64 {
    if info.is_null() { 0 } else { unsafe { (*info).si_addr() as u64 } }
}

fn write_all(file: c_int, bytes: &[u8]) {
    let _ = unsafe { libc::write(file, bytes.as_ptr().cast(), bytes.len()) };
}

fn capture(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    let Some(path) = RECORD_PATH.get() else { return };
    let file = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o600,
        )
    };
    if file < 0 {
        return;
    }
    let time = u64::try_from(unsafe { libc::time(core::ptr::null_mut()) }).unwrap_or(0);
    let fault = fault_address(info);
    write_all(file, header(time, signal, fault).bytes());
    let (program, frame) = registers(context);
    let mut frames = [0u64; MAX_FRAMES];
    let count = walk(program, frame, &mut frames);
    unsafe { libc::alarm(SYMBOLIZE_SECONDS) };
    for (index, address) in frames[..count].iter().enumerate() {
        write_all(file, frame_line(index, *address, image_of(*address)).bytes());
    }
    unsafe {
        libc::alarm(0);
        libc::close(file);
    }
}

fn restore(signal: c_int) {
    let previous = PREVIOUS
        .get()
        .and_then(|actions| actions.iter().find(|(number, _)| *number == signal))
        .map(|(_, action)| *action);
    let fallback = {
        let mut action: libc::sigaction = unsafe { core::mem::zeroed() };
        action.sa_sigaction = libc::SIG_DFL;
        action
    };
    unsafe { libc::sigaction(signal, &raw const *previous.as_ref().unwrap_or(&fallback), core::ptr::null_mut()) };
}

extern "C" fn on_crash(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    if !HANDLING.swap(true, Ordering::AcqRel) {
        capture(signal, info, context);
    }
    restore(signal);
    unsafe { libc::raise(signal) };
}

fn install_alternate_stack() {
    let mut current: libc::stack_t = unsafe { core::mem::zeroed() };
    if unsafe { libc::sigaltstack(core::ptr::null(), &raw mut current) } != 0 || current.ss_flags & libc::SS_DISABLE == 0 {
        return;
    }
    let memory = Box::leak(vec![0u8; ALTERNATE_STACK_BYTES].into_boxed_slice());
    let stack = libc::stack_t {
        ss_sp: memory.as_mut_ptr().cast(),
        ss_size: memory.len(),
        ss_flags: 0,
    };
    unsafe { libc::sigaltstack(&raw const stack, core::ptr::null_mut()) };
}

pub fn install(state: &Path) {
    let Ok(path) = CString::new(exit_record::file(state).as_os_str().as_bytes()) else {
        return;
    };
    if RECORD_PATH.set(path).is_err() {
        return;
    }
    install_alternate_stack();
    let mut previous = Vec::with_capacity(SIGNALS.len());
    for (signal, _) in SIGNALS {
        let mut action: libc::sigaction = unsafe { core::mem::zeroed() };
        action.sa_sigaction = on_crash as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        unsafe { libc::sigemptyset(&raw mut action.sa_mask) };
        let mut prior: libc::sigaction = unsafe { core::mem::zeroed() };
        if unsafe { libc::sigaction(signal, &raw const action, &raw mut prior) } == 0 {
            previous.push((signal, prior));
        }
    }
    let _ = PREVIOUS.set(previous);
}

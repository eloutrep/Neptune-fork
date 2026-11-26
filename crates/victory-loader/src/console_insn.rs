//! Instructions the console's CPU (Zen 2) has and an Intel PC's lacks, emulated: the title's
//! code raises STATUS_ILLEGAL_INSTRUCTION on them (the title zeroes memory with a `clzero` loop at
//! its first frames), and the vectored handler steps over them here.
//!
//! Ported from XCL (github.com/ivall/xcl, GPL-2.0-only): `insn.rs` (decoder, as
//! `console_insn_decode.rs`, unchanged) and `eh.rs` `emulate_console_only`.

#[path = "console_insn_decode.rs"]
mod decode;

use decode::ConsoleOnly;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

const CONTINUE_EXECUTION: i32 = -1;

/// Whether what Windows said about memory is remembered per thread (the regions it found
/// writable, the code bytes it found readable) and not asked again at every emulated
/// instruction. A query walks the pages of the region it answers for: asked from outside, it
/// took 2-9 ms in the title's heaps of 0.6-2.2 GB and 89 ms in its 6.2 GB page pool (run 30),
/// and the title zeroes blocks of them with `clzero` loops all through a frame: six of its
/// threads spent 25-78 % of their time inside that query (runs 29 and 30), about 27 s of
/// processor time in Windows per 9 s frame. On by default; `VICTORY_CLZERO_ASK=1` asks every
/// time, as before.
fn remembers() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CLZERO_ASK").is_none_or(|v| v != "1"))
}

/// Answers a remembered region gives before Windows is asked about it again: one freed or
/// protected meanwhile is forgotten then.
const ANSWERS: u32 = 4096;

thread_local! {
    /// The regions Windows last said are committed and writable (start, end), newest first,
    /// and the answers they gave since they were emptied.
    static WRITABLE: Cell<([(usize, usize); 4], u32)> = const { Cell::new(([(0, 0); 4], 0)) };
    /// Faulting addresses and the code bytes found readable there, newest first.
    static CODE: Cell<[(usize, usize); 8]> = const { Cell::new([(0, 0); 8]) };
}

/// Instructions emulated, the times Windows was asked about memory for them, and the bytes
/// `clzero` loops zeroed, since the start.
static EMULATED: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);
static ZEROED: AtomicU64 = AtomicU64::new(0);

fn readable(va: usize, bytes: usize) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let found = unsafe { VirtualQuery(va as *const _, &mut m, size_of_val(&m)) } != 0;
    ASKED.fetch_add(1, Relaxed);
    found && m.State == MEM_COMMIT && m.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 && m.BaseAddress as usize + m.RegionSize >= va + bytes
}

/// (Reviewer) Whether `bytes` at `va` are committed, readable code: memory the CPU may execute.
/// Instructions are replaced where they stand only there; an instruction handed to the
/// emulation from data memory (the emulation's own tests use stack buffers) is emulated, not
/// rewritten, and does not decide where [`NEAR`] goes.
fn code_at(va: usize, bytes: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
        VirtualQuery,
    };
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let found = unsafe { VirtualQuery(va as *const _, &mut m, size_of_val(&m)) } != 0;
    ASKED.fetch_add(1, Relaxed);
    let exec = PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    found
        && m.State == MEM_COMMIT
        && m.Protect & PAGE_GUARD == 0
        && m.Protect & exec != 0
        && m.Protect & PAGE_EXECUTE == 0
        && m.BaseAddress as usize + m.RegionSize >= va + bytes
}

fn writable(va: usize, bytes: usize) -> bool {
    writable_to(va, va + bytes) == Some(va + bytes)
}

/// Where the committed, writable memory that `va` lies in ends, at most `end`; None if `va`
/// is not in such memory. A region found is remembered ([`remembers`]).
/// shortcut: a remembered region that was freed or protected since is written all the same
/// for up to [`ANSWERS`] answers: the write then faults inside the handler, which the guard
/// on view memory opens as it does any write, and which is a crash otherwise (as the
/// unchecked single-line emulation behind this one already is).
fn writable_to(va: usize, end: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualQuery};
    let remember = remembers();
    if remember {
        let (regions, answers) = WRITABLE.with(Cell::get);
        if let Some(&(_, to)) = regions.iter().find(|&&(from, to)| from <= va && va < to) {
            let next = if answers >= ANSWERS { ([(0, 0); 4], 0) } else { (regions, answers + 1) };
            WRITABLE.with(|w| w.set(next));
            return Some(to.min(end));
        }
    }
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let found = unsafe { VirtualQuery(va as *const _, &mut m, size_of_val(&m)) } != 0;
    ASKED.fetch_add(1, Relaxed);
    if !found || m.State != MEM_COMMIT || m.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE) == 0 {
        return None;
    }
    let (from, to) = (m.BaseAddress as usize, m.BaseAddress as usize + m.RegionSize);
    if remember {
        WRITABLE.with(|w| {
            let (mut regions, answers) = w.get();
            regions.rotate_right(1);
            regions[0] = (from, to);
            w.set((regions, answers));
        });
    }
    Some(to.min(end))
}

/// (Neptune) The title waits in loops of MONITORX and MWAITX, which this CPU lacks: every pass
/// was two exceptions (a fifth of the title's main thread in one sample). The three bytes
/// become a NOP, or PAUSE and a NOP, the first time each is met: the loop then spins as a PC
/// one does. Written with the byte behind them in one store, so a thread running into the
/// instruction meanwhile sees the old one or the new one. `VICTORY_PATCH_WAITS=0`: as before.
fn patch_wait(rip: usize, len: usize, bytes: [u8; 3]) {
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if len != 3 || !*ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_WAITS").is_none_or(|v| v != "0")) {
        return;
    }
    if !code_at(rip, 4) {
        return;
    }
    let mut old = 0u32;
    // SAFETY: four readable bytes of code, made writable for one store and restored; the
    // fourth byte is written back as it was read.
    unsafe {
        if VirtualProtect(rip as *const _, 4, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
            let behind = *((rip + 3) as *const u8);
            let word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], behind]);
            std::ptr::write_unaligned(rip as *mut u32, word);
            VirtualProtect(rip as *const _, 4, old, &mut old);
            static TOLD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if TOLD.fetch_add(1, Relaxed) < 8 {
                tracing::info!(at = format_args!("{rip:#x}"), "a wait instruction this CPU lacks: replaced where it stands");
            }
        }
    }
}

/// (Neptune) Instructions emulated so far by kind: clzero, clzero loops, monitorx/mwaitx,
/// rdpru, rdpid, extrq, insertq, others.
static KINDS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Clzero loops replaced where they stand ([`patch_clzero_loop`]).
static LOOPS_REPLACED: AtomicU64 = AtomicU64::new(0);

/// Executable memory near the title's code for [`patch_clzero_loop`]: its start, how much
/// of it is used, its size (0: not made yet; `usize::MAX`: it could not be made).
static NEAR: std::sync::Mutex<(usize, usize, usize)> = std::sync::Mutex::new((0, 0, 0));

/// Makes [`NEAR`] the first time: within reach of a 32-bit jump from the title's code at
/// `rip`, tried every 16 MiB, below and above.
fn make_near(near: &mut (usize, usize, usize), rip: usize) {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
    const SIZE: usize = 64 << 10;
    if near.2 != 0 {
        return;
    }
    let base = rip & !0xFFFF;
    let mut made = 0usize;
    'find: for step in 1..=100usize {
        for at in [base.wrapping_sub(step << 24), base.wrapping_add(step << 24)] {
            // SAFETY: a reservation of our own, where the address is free.
            let p = unsafe { VirtualAlloc(at as *const _, SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) } as usize;
            if p != 0 {
                made = p;
                break 'find;
            }
        }
    }
    *near = if made == 0 { (0, 0, usize::MAX) } else { (made, 0, SIZE) };
}

/// Whether `rip` holds a jump into [`NEAR`]: an instruction another thread replaced
/// between this thread's exception and its look at the bytes. Running it again runs the
/// replacement.
fn replaced_meanwhile(rip: usize) -> bool {
    if !readable(rip, 5) {
        return false;
    }
    // SAFETY: five readable bytes.
    let b = unsafe { std::slice::from_raw_parts(rip as *const u8, 5) };
    if b[0] != 0xE9 {
        return false;
    }
    let to = (rip as i64 + 5 + i64::from(i32::from_le_bytes([b[1], b[2], b[3], b[4]]))) as usize;
    let Ok(near) = NEAR.lock() else { return false };
    near.2 != 0 && near.2 != usize::MAX && (near.0..near.0 + near.2).contains(&to)
}

/// (Builder) The trampoline for `insertq xmm(dst), xmm(src), len, idx` (immediate form):
/// the field put with general registers, which are saved, as are the flags; the high
/// quadword of `dst` is zeroed, as [`emulate`] does. Ends with `tail` (a `jmp back` or, in
/// tests, a `ret`).
fn insertq_code(dst: u8, src: u8, len: u8, idx: u8, tail: &[u8]) -> Vec<u8> {
    let (dst, src, idx) = (dst & 15, src & 15, idx & 63);
    // The mask decode::insertq uses: `len` ones (64 for 0) at `idx`, cut at bit 63.
    let mask = decode::insertq(0, u64::MAX, len, idx);
    let rex = |x: u8| 0x48 | ((x >> 3) << 2); // REX.W, and REX.R for xmm8-15
    let mut c = vec![
        0x9C, // pushfq
        0x50, // push rax
        0x51, // push rcx
        0x52, // push rdx
        0x66, rex(src), 0x0F, 0x7E, 0xC0 | (src & 7) << 3, // movq rax, xmm(src)
    ];
    if idx != 0 {
        c.extend_from_slice(&[0x48, 0xC1, 0xE0, idx]); // shl rax, idx
    }
    c.extend_from_slice(&[0x48, 0xB9]); // mov rcx, mask
    c.extend_from_slice(&mask.to_le_bytes());
    c.extend_from_slice(&[
        0x48, 0x21, 0xC8, // and rax, rcx
        0x48, 0xF7, 0xD1, // not rcx
        0x66, rex(dst), 0x0F, 0x7E, 0xC2 | (dst & 7) << 3, // movq rdx, xmm(dst)
        0x48, 0x21, 0xCA, // and rdx, rcx
        0x48, 0x09, 0xD0, // or rax, rdx
        0x66, rex(dst), 0x0F, 0x6E, 0xC0 | (dst & 7) << 3, // movq xmm(dst), rax (high quadword zeroed)
        0x5A, // pop rdx
        0x59, // pop rcx
        0x58, // pop rax
        0x9D, // popfq
    ]);
    c.extend_from_slice(tail);
    c
}

/// (Builder) The title has 19 `insertq` with immediates (SSE4a, which Intel CPUs lack), and
/// every one run was an exception: a trip into Windows and back, thousands of cycles. The
/// instruction (6 or 7 bytes) becomes a jump to [`insertq_code`] the first time it is met;
/// the jump and the bytes after it up to eight go in with one store, so a thread arriving
/// meanwhile runs the old instruction (and is emulated) or the jump. The rest of the
/// instruction's bytes become `int3`, never reached: the instruction was only entered at its
/// start. `VICTORY_PATCH_INSERTQ=0`: emulated every time, as before.
fn patch_insertq(rip: usize, len: usize, dst: u8, src: u8, ilen: u8, idx: u8) {
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_INSERTQ").is_none_or(|v| v != "0")) {
        return;
    }
    // Room for the jump, and the eight bytes written in one cache line.
    if !(5..=8).contains(&len) || rip % 64 > 56 || !code_at(rip, 8) {
        return;
    }
    let Ok(mut near) = NEAR.lock() else { return };
    // SAFETY: eight readable bytes of code.
    let now = unsafe { std::ptr::read_unaligned(rip as *const [u8; 8]) };
    if now[0] == 0xE9 {
        // Another thread replaced it already.
        return;
    }
    make_near(&mut near, rip);
    if near.2 == usize::MAX || near.1 + 80 > near.2 {
        return;
    }
    let at = near.0 + near.1;
    let mut code = insertq_code(dst, src, ilen, idx, &[0xE9]);
    let from = at + code.len() + 4;
    let Ok(rel_back) = i32::try_from((rip + len) as i64 - from as i64) else { return };
    code.extend_from_slice(&rel_back.to_le_bytes());
    let Ok(rel_there) = i32::try_from(at as i64 - (rip as i64 + 5)) else { return };
    // SAFETY: memory of our own, with room (checked above); nothing runs it yet.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len()) };
    near.1 += code.len().next_multiple_of(16);
    // The trampoline is published (flushed) before anything jumps to it; if it cannot be,
    // nothing jumps to it: the instruction stays emulated (its room in NEAR stays used).
    if !flush_code(at, code.len()) {
        tracing::warn!(at = format_args!("{rip:#x}"), "insertq not replaced: its trampoline could not be flushed");
        return;
    }
    let mut word = now;
    word[..5].copy_from_slice(&[0xE9, rel_there.to_le_bytes()[0], rel_there.to_le_bytes()[1], rel_there.to_le_bytes()[2], rel_there.to_le_bytes()[3]]);
    word[5..len].fill(0xCC);
    let mut old = 0u32;
    // SAFETY: the instruction's bytes and those behind it up to eight, made writable for one
    // store and restored; the bytes behind the instruction are written back as they were read.
    unsafe {
        if VirtualProtect(rip as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
            std::ptr::write_unaligned(rip as *mut u64, u64::from_le_bytes(word));
            VirtualProtect(rip as *const _, 8, old, &mut old);
            // The store is done either way (and x86 keeps instruction fetch coherent with
            // it); a failed flush is logged, not undone.
            if !flush_code(rip, 8) {
                tracing::warn!(at = format_args!("{rip:#x}"), "a replaced insertq could not be flushed");
            }
            let n = INSERTQ_REPLACED.fetch_add(1, Relaxed) + 1;
            if n <= 32 {
                tracing::info!(at = format_args!("{rip:#x}"), dst, src, len = ilen, idx, n, "an insertq replaced where it stands");
            }
        }
    }
}

/// `insertq` replaced where they stand ([`patch_insertq`]).
static INSERTQ_REPLACED: AtomicU64 = AtomicU64::new(0);

/// `FlushInstructionCache` for `len` bytes of code at `at` in this process, as Windows asks
/// after code is written or changed; whether it succeeded.
fn flush_code(at: usize, len: usize) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: a range of this process's own code; the call only flushes.
    unsafe { FlushInstructionCache(GetCurrentProcess(), at as *const _, len) != 0 }
}

/// (Neptune) The title zeroes memory with `clzero; add rax, 40h; cmp rax, <reg>; jb` loops,
/// and this CPU has no CLZERO: every run of such a loop was an exception, a trip into Windows
/// and back and through every handler (8 million in five minutes, some 2,600 a frame, on the
/// threads that record the frame's draws). The twelve bytes of the loop become a jump to a
/// few instructions of ours that do what the emulation did: zero `[rax, reg)` if `reg` is
/// above `rax`, leave `reg` in `rax`, with the flags of the loop's last compare. Other
/// registers are as they were. `VICTORY_PATCH_CLZERO=0`: emulated every time, as before.
fn patch_clzero_loop(rip: usize, end_reg: u8) {
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_PATCH_CLZERO").is_none_or(|v| v != "0")) {
        return;
    }
    let r = end_reg & 15;
    // Not against rax or rsp (the code below pushes), and the first eight bytes in one
    // cache line: they are written with one store, so that a thread arriving there
    // meanwhile runs the old loop or the jump.
    if r == 0 || r == 4 || rip % 64 > 56 || !code_at(rip, 12) {
        return;
    }
    let Ok(mut near) = NEAR.lock() else { return };
    // SAFETY: twelve readable bytes of code.
    let now = unsafe { std::slice::from_raw_parts(rip as *const u8, 12) };
    if now[0] != 0x0F || now[1] != 0x01 || now[2] != 0xFC {
        // Another thread replaced it already.
        return;
    }
    make_near(&mut near, rip);
    if near.2 == usize::MAX || near.1 + 48 > near.2 {
        return;
    }
    let at = near.0 + near.1;
    let back = rip + 12;
    let rex = 0x48 | u8::from(r >= 8);
    let mut code: Vec<u8> = vec![
        0x57,                           // push rdi
        0x51,                           // push rcx
        rex, 0x8B, 0xC8 | (r & 7),      // mov rcx, reg (the end)
        0x48, 0x89, 0xC7,               // mov rdi, rax (the start)
        0x48, 0x29, 0xF9,               // sub rcx, rdi (the bytes)
        0x76, 0x04,                     // jbe +4: nothing to zero
        0x31, 0xC0,                     // xor eax, eax
        0xF3, 0xAA,                     // rep stosb
        0x59,                           // pop rcx
        0x5F,                           // pop rdi
        rex, 0x8B, 0xC0 | (r & 7),      // mov rax, reg
        rex, 0x3B, 0xC0 | (r & 7),      // cmp rax, reg
        0xE9,                           // jmp back
    ];
    let from = at + code.len() + 4;
    let Ok(rel_back) = i32::try_from(back as i64 - from as i64) else { return };
    code.extend_from_slice(&rel_back.to_le_bytes());
    let Ok(rel_there) = i32::try_from(at as i64 - (rip as i64 + 5)) else { return };
    // SAFETY: memory of our own, with room (checked above); nothing runs it yet.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len()) };
    near.1 += code.len().next_multiple_of(16);
    let mut old = 0u32;
    // SAFETY: the loop's own twelve bytes, made writable for the patch and restored. The jump
    // and the three bytes behind it go in with one store; the rest of the loop is never
    // reached again (it was only entered through its first instruction).
    unsafe {
        if VirtualProtect(rip as *const _, 12, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
            let rel = rel_there.to_le_bytes();
            let word = u64::from_le_bytes([0xE9, rel[0], rel[1], rel[2], rel[3], 0xCC, 0xCC, 0xCC]);
            std::ptr::write_unaligned(rip as *mut u64, word);
            VirtualProtect(rip as *const _, 12, old, &mut old);
            let n = LOOPS_REPLACED.fetch_add(1, Relaxed) + 1;
            if n <= 16 {
                tracing::info!(at = format_args!("{rip:#x}"), end_reg = r, n, "a clzero loop replaced where it stands");
            }
        }
    }
}

/// An illegal instruction at `ctx.Rip`: a console-only one is emulated and stepped over
/// (`CONTINUE_EXECUTION`); anything else returns 0 (the crash report and the title's handlers
/// see it).
///
/// # Safety
/// `ctx` is the faulting thread's context, from the exception being dispatched.
pub(crate) unsafe fn emulate(ctx: &mut CONTEXT) -> i32 {
    let rip = ctx.Rip as usize;
    // The same few instructions fault again and again: their bytes are asked about once.
    let known = if remembers() { CODE.with(Cell::get) } else { [(0, 0); 8] };
    let n = match known.iter().find(|&&(at, n)| at == rip && n > 0) {
        Some(&(_, n)) => n,
        None => {
            if !readable(rip, 1) {
                return 0;
            }
            let n = (1..=16).rev().find(|&n| readable(rip, n)).unwrap_or(0);
            if remembers() {
                let mut known = known;
                known.rotate_right(1);
                known[0] = (rip, n);
                CODE.with(|c| c.set(known));
            }
            n
        }
    };
    // SAFETY: `n` bytes at `rip` are readable.
    let code = unsafe { std::slice::from_raw_parts(rip as *const u8, n) };
    let Some((what, len)) = decode::decode(code) else {
        // (Builder) Replaced by another thread after this one's exception: run it again.
        return if replaced_meanwhile(rip) { CONTINUE_EXECUTION } else { 0 };
    };
    // (Neptune) What kind, for the counts in the log, and so that the lock below is only
    // taken until each kind has been seen once (it was taken for every instruction, by
    // every thread).
    let kind = match what {
        ConsoleOnly::Clzero => 0,
        ConsoleOnly::ClzeroLoop { .. } => 1,
        ConsoleOnly::Monitorx | ConsoleOnly::Mwaitx => 2,
        ConsoleOnly::Rdpru => 3,
        ConsoleOnly::Rdpid(_) => 4,
        ConsoleOnly::Extrq { .. } => 5,
        ConsoleOnly::Insertq { .. } => 6,
        _ => 7,
    };
    KINDS[kind].fetch_add(1, Relaxed);
    static SEEN_ALL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static SEEN: std::sync::Mutex<Vec<std::mem::Discriminant<ConsoleOnly>>> = std::sync::Mutex::new(Vec::new());
    if SEEN_ALL.load(Relaxed) & (1 << kind) == 0
        && let Ok(mut seen) = SEEN.lock()
        && !seen.contains(&std::mem::discriminant(&what))
    {
        if kind != 2 && kind != 5 && kind != 6 {
            // (Kinds of one instruction each: seen for good.)
            SEEN_ALL.fetch_or(1 << kind, Relaxed);
        }
        seen.push(std::mem::discriminant(&what));
        if what != ConsoleOnly::Ud2 {
            tracing::warn!(instruction = ?what, at = format_args!("{rip:#x}"), "a console CPU instruction this CPU lacks: emulated (logged once)");
        }
    }
    match what {
        ConsoleOnly::Ud2 => return 0,
        ConsoleOnly::Clwb => {
            // nothing to write back on the PC: patched to NOPs, no exception next time
            use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
            let mut old = 0u32;
            // SAFETY: the instruction's own bytes, made writable for the patch and restored.
            unsafe {
                if VirtualProtect(rip as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
                    std::slice::from_raw_parts_mut(rip as *mut u8, len).fill(0x90);
                    VirtualProtect(rip as *const _, len, old, &mut old);
                }
            }
        }
        ConsoleOnly::Monitorx => patch_wait(rip, len, [0x0F, 0x1F, 0x00]),
        ConsoleOnly::Mwaitx => {
            std::hint::spin_loop();
            patch_wait(rip, len, [0xF3, 0x90, 0x90]);
        }
        ConsoleOnly::Clzero => {
            // with an address-size prefix (0x67) the line is at EAX, zero-extended
            let a32 = code[..len - 3].contains(&0x67);
            let line = (if a32 { ctx.Rax & 0xFFFF_FFFF } else { ctx.Rax } as usize) & !63;
            if !writable(line, 64) {
                return 0; // the real instruction faults there too
            }
            // SAFETY: the 64-byte line is committed and writable.
            unsafe { std::ptr::write_bytes(line as *mut u8, 0, 64) };
        }
        ConsoleOnly::ClzeroLoop { end_reg } => {
            // the whole `clzero; add rax,40h; cmp rax,end; jb` loop at once
            let regs: [u64; 16] = [
                ctx.Rax, ctx.Rcx, ctx.Rdx, ctx.Rbx, ctx.Rsp, ctx.Rbp, ctx.Rsi, ctx.Rdi, ctx.R8, ctx.R9, ctx.R10, ctx.R11, ctx.R12, ctx.R13, ctx.R14, ctx.R15,
            ];
            let end = regs[end_reg as usize & 15] as usize;
            let start = ctx.Rax as usize;
            if end > start && end - start < 2 << 30 {
                // Region by region: a block may lie across several (the title's pages are
                // mapped one view each), and one answer for all of it was a refusal, after
                // which every 64-byte line took an exception of its own.
                let mut at = start;
                while at < end {
                    let Some(to) = writable_to(at, end) else { break };
                    // SAFETY: committed and writable from `at` to `to`.
                    unsafe { std::ptr::write_bytes(at as *mut u8, 0, to - at) };
                    at = to;
                }
                if at == start {
                    return 0;
                }
                ZEROED.fetch_add((at - start) as u64, Relaxed);
                if at < end {
                    // What follows is not writable: the loop goes on there (the same
                    // instruction again), where the real one faults too.
                    ctx.Rax = at as u64;
                    return CONTINUE_EXECUTION;
                }
            }
            ctx.Rax = end as u64;
            patch_clzero_loop(rip, end_reg);
        }
        ConsoleOnly::Rdpru => {
            let mut v = 0i64;
            // SAFETY: a valid out pointer.
            unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut v) };
            let v = if ctx.Rcx as u32 <= 1 { v as u64 } else { 0 };
            ctx.Rax = v & 0xFFFF_FFFF;
            ctx.Rdx = v >> 32;
        }
        ConsoleOnly::Rdpid(r) => {
            // SAFETY: no preconditions.
            let cpu = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessorNumber() } as u64;
            let regs: [&mut u64; 16] = [
                &mut ctx.Rax, &mut ctx.Rcx, &mut ctx.Rdx, &mut ctx.Rbx, &mut ctx.Rsp, &mut ctx.Rbp, &mut ctx.Rsi, &mut ctx.Rdi, &mut ctx.R8, &mut ctx.R9, &mut ctx.R10, &mut ctx.R11, &mut ctx.R12, &mut ctx.R13,
                &mut ctx.R14, &mut ctx.R15,
            ];
            *regs[r as usize & 15] = cpu;
        }
        // the low quadword changes; the high one is zeroed, as a Zen 5 does
        ConsoleOnly::Extrq { dst, src, len, idx } => {
            // SAFETY: the context's XMM registers (CONTEXT_FLOATING_POINT is captured for exceptions).
            let x = unsafe { &mut ctx.Anonymous.FltSave.XmmRegisters };
            let (len, idx) = match src {
                Some(s) => {
                    let c = x[s as usize & 15].Low;
                    (c as u8, (c >> 8) as u8)
                }
                None => (len, idx),
            };
            let d = &mut x[dst as usize & 15];
            d.Low = decode::extrq(d.Low, len, idx);
            d.High = 0;
        }
        ConsoleOnly::Insertq { dst, src, reg, len: field, idx } => {
            // SAFETY: as above.
            let x = unsafe { &mut ctx.Anonymous.FltSave.XmmRegisters };
            let s = x[src as usize & 15];
            let (field, at) = if reg { (s.High as u8, (s.High >> 8) as u8) } else { (field, idx) };
            let d = &mut x[dst as usize & 15];
            d.Low = decode::insertq(d.Low, s.Low, field, at);
            d.High = 0;
            if !reg {
                patch_insertq(rip, len, dst, src, field, at);
            }
        }
    }
    ctx.Rip += len as u64;
    // How often this runs at all (each one is an exception: a trip into Windows and back).
    let emulated = EMULATED.fetch_add(1, Relaxed) + 1;
    if emulated >= 1 << 16 && emulated.is_power_of_two() {
        tracing::info!(
            emulated,
            asked = ASKED.load(Relaxed),
            zeroed_mb = ZEROED.load(Relaxed) >> 20,
            clzero = KINDS[0].load(Relaxed),
            clzero_loops = KINDS[1].load(Relaxed),
            waits = KINDS[2].load(Relaxed),
            rdpru = KINDS[3].load(Relaxed),
            rdpid = KINDS[4].load(Relaxed),
            extrq = KINDS[5].load(Relaxed),
            insertq = KINDS[6].load(Relaxed),
            loops_replaced = LOOPS_REPLACED.load(Relaxed),
            insertq_replaced = INSERTQ_REPLACED.load(Relaxed),
            "console CPU instructions emulated so far, the times Windows was asked about memory for them, and what clzero loops zeroed"
        );
    }
    CONTINUE_EXECUTION
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::arch::x86_64::__m128i;

    /// Runs an [`insertq_code`] trampoline (ending in `ret`) on real registers.
    struct Exec(*mut u8);
    impl Exec {
        fn new(code: &[u8]) -> Self {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
            // SAFETY: a fresh allocation of our own, filled before it runs.
            unsafe {
                let p = VirtualAlloc(std::ptr::null(), 4096, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) as *mut u8;
                assert!(!p.is_null());
                std::ptr::copy_nonoverlapping(code.as_ptr(), p, code.len());
                Exec(p)
            }
        }

        /// (Reviewer) As [`Exec::new`], within a 32-bit jump's reach of [`NEAR`] if another
        /// test in this process has made it already (NEAR is made once, near the first code
        /// replaced; a page from anywhere may be out of reach, and the replacement then does
        /// nothing).
        fn near_jumps(code: &[u8]) -> Self {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
            let mut near = NEAR.lock().unwrap_or_else(|e| e.into_inner());
            if near.2 == 0 {
                // Not made yet: made now, near this page, under the lock (no other test can
                // make it elsewhere meanwhile).
                let exec = Self::new(code);
                make_near(&mut near, exec.0 as usize);
                return exec;
            }
            if near.2 == usize::MAX {
                return Self::new(code);
            }
            let base = near.0 & !0xFFFF;
            for step in 1..=64usize {
                for at in [base.wrapping_sub(step << 20), base.wrapping_add(step << 20)] {
                    // SAFETY: a fresh allocation of our own where the address is free, filled
                    // before it runs.
                    unsafe {
                        let p = VirtualAlloc(at as *const _, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) as *mut u8;
                        if !p.is_null() {
                            std::ptr::copy_nonoverlapping(code.as_ptr(), p, code.len());
                            return Exec(p);
                        }
                    }
                }
            }
            panic!("no free page within reach of NEAR");
        }
    }
    impl Drop for Exec {
        fn drop(&mut self) {
            use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
            // SAFETY: our own allocation, no longer run.
            unsafe { VirtualFree(self.0.cast(), 0, MEM_RELEASE) };
        }
    }

    fn xmm(low: u64, high: u64) -> __m128i {
        // SAFETY: plain data of the same size.
        unsafe { std::mem::transmute([low, high]) }
    }
    fn halves(v: __m128i) -> (u64, u64) {
        // SAFETY: plain data of the same size.
        let [l, h]: [u64; 2] = unsafe { std::mem::transmute(v) };
        (l, h)
    }

    /// The trampoline for (dst, src) on `d` and `s`, through the registers it names; also
    /// checks that rax, rcx, rdx, the flags and the source register are as they were.
    fn run(dst: u8, src: u8, len: u8, idx: u8, d: u64, s: u64) -> (u64, u64) {
        let exec = Exec::new(&insertq_code(dst, src, len, idx, &[0xC3]));
        let f = exec.0;
        let (mut a, mut b) = (xmm(d, 0x1111), xmm(s, 0x2222));
        let (mut rax, mut rcx, mut rdx) = (0xA0A0u64, 0xC1C1u64, 0xD2D2u64);
        let flags: u64;
        macro_rules! call {
            ($d:tt, $s:tt) => {
                // SAFETY: the trampoline saves and restores what it uses but `dst`, and returns.
                unsafe {
                    std::arch::asm!(
                        "stc", "call {f}", "pushfq", "pop {fl}",
                        f = in(reg) f, fl = out(reg) flags,
                        inout($d) a, inout($s) b,
                        inout("rax") rax, inout("rcx") rcx, inout("rdx") rdx,
                    )
                }
            };
        }
        match (dst, src) {
            (0, 1) => call!("xmm0", "xmm1"),
            (1, 0) => call!("xmm1", "xmm0"),
            (9, 12) => call!("xmm9", "xmm12"),
            (15, 3) => call!("xmm15", "xmm3"),
            _ => unreachable!(),
        }
        assert_eq!((rax, rcx, rdx), (0xA0A0, 0xC1C1, 0xD2D2), "general registers kept");
        assert_eq!(flags & 1, 1, "carry flag kept");
        assert_eq!(halves(b), (s, 0x2222), "source kept");
        halves(a)
    }

    #[test]
    fn insertq_trampoline_matches_the_emulation() {
        let values = [0u64, u64::MAX, 0x0123_4567_89AB_CDEF, 0xF0F0_0F0F_5555_AAAA];
        let fields = [(0u8, 0u8), (8, 8), (16, 16), (1, 63), (4, 60), (12, 20), (63, 1), (32, 40), (7, 0), (64, 0)];
        for (dst, src) in [(0u8, 1u8), (1, 0), (9, 12), (15, 3)] {
            for &(len, idx) in &fields {
                for &d in &values {
                    for &s in &values {
                        let want = decode::insertq(d, s, len, idx);
                        assert_eq!(
                            run(dst, src, len, idx, d, s),
                            (want, 0),
                            "insertq xmm{dst}, xmm{src}, {len}, {idx} on {d:#x}, {s:#x}"
                        );
                    }
                }
            }
        }
    }

    /// The publication path as the handler takes it: a real `insertq xmm0, xmm1, 8, 16`
    /// (then `ret`) in executable memory is replaced where it stands, the bytes behind it are
    /// kept, a second replacement (another thread's) changes nothing, a thread that trapped
    /// before the replacement is told to run the jump, and the replaced code computes what
    /// the emulation does.
    #[test]
    fn insertq_is_replaced_where_it_stands_and_runs() {
        const INSERTQ: [u8; 6] = [0xF2, 0x0F, 0x78, 0xC1, 0x08, 0x10];
        let mut code = INSERTQ.to_vec();
        code.push(0xC3); // ret
        let exec = Exec::near_jumps(&code);
        let rip = exec.0 as usize; // a fresh allocation: 64-byte aligned
        assert_eq!(decode::decode(&code), Some((ConsoleOnly::Insertq { dst: 0, src: 1, reg: false, len: 8, idx: 16 }, 6)));
        assert!(!replaced_meanwhile(rip), "not replaced yet");

        patch_insertq(rip, 6, 0, 1, 8, 16);
        // SAFETY: our own executable allocation.
        let after = unsafe { std::ptr::read_unaligned(rip as *const [u8; 8]) };
        assert_eq!(after[0], 0xE9, "a jump where the instruction began");
        assert_eq!(after[5], 0xCC, "the instruction's other byte is int3");
        assert_eq!(after[6], 0xC3, "the bytes behind the instruction are kept");
        assert!(replaced_meanwhile(rip), "a thread that trapped on the old bytes runs the jump");

        patch_insertq(rip, 6, 0, 1, 8, 16);
        // SAFETY: as above.
        let again = unsafe { std::ptr::read_unaligned(rip as *const [u8; 8]) };
        assert_eq!(again, after, "a second replacement changes nothing");

        for (d, s) in [(0u64, u64::MAX), (u64::MAX, 0xAB), (0x0123_4567_89AB_CDEF, 0xF0F0_0F0F_5555_AAAA)] {
            let (mut a, b) = (xmm(d, 0x1111), xmm(s, 0x2222));
            // SAFETY: the replaced code jumps to the trampoline, which keeps every register
            // but xmm0 (whose high half it zeroes) and comes back to the `ret`.
            unsafe { std::arch::asm!("call {f}", f = in(reg) rip, inout("xmm0") a, in("xmm1") b) };
            assert_eq!(halves(a), (decode::insertq(d, s, 8, 16), 0), "insertq on {d:#x}, {s:#x}");
        }
    }

    /// (Reviewer) An insertq handed to the emulation from data memory (as crash.rs's tests do,
    /// from a stack buffer) is emulated, not rewritten: the stack is not made executable and
    /// written, and NEAR is not placed near it (which made the test above fail one run in
    /// three when the tests ran in parallel: its code page was out of a 32-bit jump's reach).
    #[test]
    fn only_executable_code_is_replaced() {
        let mut data = [0xF2u8, 0x0F, 0x78, 0xC1, 0x08, 0x10, 0xC3, 0xCC];
        let at = data.as_mut_ptr() as usize;
        assert!(!code_at(at, 8), "a stack buffer is not code");
        if at % 64 <= 56 {
            patch_insertq(at, 6, 0, 1, 8, 16);
        }
        assert_eq!(data[0], 0xF2, "data memory is left as it was");
        let exec = Exec::new(&[0x90; 16]);
        assert!(code_at(exec.0 as usize, 8), "an executable allocation is code");
    }
}

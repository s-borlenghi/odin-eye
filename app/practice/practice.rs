//! The program that the tutorial of the app is about. It is small and harmless, and was written
//! only for that. Nobody needs to run it: the app opens it from its own memory.
//!
//! It asks for a number. If the number is right, it notes that in the registry and shows a text
//! that is not readable in the file.
//!
//! `practice.bin` is made from this file, on Windows in this folder:
//! rustc practice.rs -o practice.bin --edition 2024 -C opt-level=s -C panic=abort -C strip=symbols
//!   -C link-args="/ENTRY:start /SUBSYSTEM:CONSOLE /NODEFAULTLIB /DEBUG:NONE /Brepro kernel32.lib advapi32.lib"
//! After a change, the addresses in `app/src/guide/practice.ts` must be changed too. A test of the
//! app says which ones are wrong.
#![no_std]
#![no_main]

use core::ffi::c_void;

type Handle = *mut c_void;

unsafe extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn WriteFile(file: Handle, data: *const u8, size: u32, written: *mut u32, _: Handle) -> i32;
    fn ReadFile(file: Handle, data: *mut u8, size: u32, read: *mut u32, _: Handle) -> i32;
    fn IsDebuggerPresent() -> i32;
    fn ExitProcess(code: u32) -> !;
    fn RegSetKeyValueW(
        key: usize,
        path: *const u16,
        name: *const u16,
        kind: u32,
        data: *const c_void,
        size: u32,
    ) -> i32;
}

const INPUT: u32 = -10_i32 as u32;
const OUTPUT: u32 = -11_i32 as u32;
const CURRENT_USER: usize = 0x8000_0001;
const NUMBER: u32 = 4;

// None of the hidden letters looks like a letter.
const KEY: u8 = 0xA5;
const LENGTH: usize = 25;
static HIDDEN: [u8; LENGTH + 1] = hide(b"The secret word is MIMIR.");
static mut SHOWN: [u8; LENGTH + 1] = [0; LENGTH + 1];
static mut LINE: [u8; 32] = [0; 32];

/// With a 0 at the end, so that the next text does not start here.
const fn hide(text: &[u8; LENGTH]) -> [u8; LENGTH + 1] {
    let mut hidden = [0; LENGTH + 1];
    let mut place = 0;
    while place < LENGTH {
        hidden[place] = text[place] ^ KEY;
        place += 1;
    }
    hidden
}

const fn wide<const N: usize>(text: &[u8; N]) -> [u16; N] {
    let mut letters = [0; N];
    let mut place = 0;
    while place < N {
        letters[place] = text[place] as u16;
        place += 1;
    }
    letters
}

static PATH: [u16; 25] = wide(b"Software\\Odin Eye Lesson\0");
static NAME: [u16; 7] = wide(b"Solved\0");

#[unsafe(no_mangle)]
pub extern "system" fn start() -> ! {
    unsafe {
        write(c"Which number am I thinking of? ".as_ptr().cast());
        if IsDebuggerPresent() != 0 {
            write(c"Hello debugger! ".as_ptr().cast());
        }
        if is_right(read_number()) != 0 {
            write(c"That is right.\r\n".as_ptr().cast());
            remember();
            write(uncover());
        } else {
            write(c"Wrong number. Try again.\r\n".as_ptr().cast());
        }
        ExitProcess(0)
    }
}

/// The result is 1 if it is the right number.
#[inline(never)]
extern "system" fn is_right(number: u32) -> u32 {
    u32::from(number.wrapping_mul(3).wrapping_add(7) == 0xF67)
}

#[inline(never)]
unsafe extern "system" fn read_number() -> u32 {
    unsafe {
        let mut size = 0;
        let line = (&raw mut LINE).cast::<u8>();
        ReadFile(
            GetStdHandle(INPUT),
            line,
            32,
            &mut size,
            core::ptr::null_mut(),
        );
        let mut number: u32 = 0;
        let mut place = 0;
        while place < size as usize {
            let digit = line.add(place).read_volatile().wrapping_sub(b'0');
            if digit > 9 {
                break;
            }
            number = number.wrapping_mul(10).wrapping_add(digit.into());
            place += 1;
        }
        number
    }
}

#[inline(never)]
unsafe extern "system" fn write(text: *const u8) {
    unsafe {
        let mut size = 0;
        while text.add(size).read_volatile() != 0 {
            size += 1;
        }
        let mut written = 0;
        WriteFile(
            GetStdHandle(OUTPUT),
            text,
            size as u32,
            &mut written,
            core::ptr::null_mut(),
        );
    }
}

#[inline(never)]
unsafe extern "system" fn remember() {
    let solved: u32 = 1;
    unsafe {
        let data = (&raw const solved).cast();
        RegSetKeyValueW(CURRENT_USER, PATH.as_ptr(), NAME.as_ptr(), NUMBER, data, 4);
    }
}

/// Makes the hidden text readable and says where it is.
#[inline(never)]
unsafe extern "system" fn uncover() -> *const u8 {
    unsafe {
        let mut shown = (&raw mut SHOWN).cast::<u8>();
        let mut place = 0;
        while place < LENGTH {
            let letter = HIDDEN.as_ptr().add(place).read_volatile() ^ KEY;
            shown.add(place).write_volatile(letter);
            place += 1;
        }
        // No instruction, but now the compiler does not know the result where this is called.
        core::arch::asm!("", inout("rax") shown, options(pure, nomem, nostack, preserves_flags));
        shown
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

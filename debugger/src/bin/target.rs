//! A small invented program for the tests of the debugger. It only calculates.

use std::hint::black_box;

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn double_it(number: u32) -> u32 {
    black_box(number) * 2
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn count_down(number: u32) -> u32 {
    match black_box(number) {
        0 => 0,
        number => count_down(number - 1) + 1,
    }
}

#[cfg(windows)]
fn say(text: &str) {
    // SAFETY: the text ends with a zero.
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringA(text.as_ptr()) }
}

#[cfg(windows)]
fn is_debugged() -> bool {
    // SAFETY: it only reads what Windows knows about this program.
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::IsDebuggerPresent() != 0 }
}

#[cfg(not(windows))]
fn say(_: &str) {}

#[cfg(not(windows))]
fn is_debugged() -> bool {
    false
}

fn break_here() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: it only calls the debugger.
    unsafe {
        std::arch::asm!("int3")
    }
}

fn main() {
    say(&format!(
        "{:p} {:p}\0",
        double_it as *const (), count_down as *const ()
    ));
    let what = std::env::args().nth(1).unwrap_or_default();
    let code = match what.as_str() {
        "double" => double_it(21),
        "count" => count_down(5),
        "crash" => {
            // SAFETY: none. This is the error that the test wants to see.
            unsafe { black_box(0x10 as *const u32).read_volatile() }
        }
        "debugged" => u32::from(is_debugged()),
        "break" => {
            break_here();
            4
        }
        "threads" => {
            let all: Vec<_> = (0..4)
                .map(|_| std::thread::spawn(|| (0..50).map(double_it).sum::<u32>()))
                .collect();
            all.into_iter().map(|one| one.join().unwrap()).sum::<u32>() / 100
        }
        "busy" => {
            let work = || {
                loop {
                    double_it(1);
                }
            };
            let all: Vec<_> = (0..4).map(|_| std::thread::spawn(work)).collect();
            all.into_iter().for_each(|one| one.join().unwrap());
            0
        }
        // A number that grows, and one that decides when the program ends.
        "count_up" => {
            let mut numbers = Box::new([0x5EED_0001_u32, 0x5EED_1000]);
            say(&format!("{:p}\0", numbers.as_ptr()));
            loop {
                let numbers = black_box(&mut *numbers);
                numbers[0] += 1;
                if numbers[1] == 77 {
                    break 5;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        // A new thread writes the same number again and again.
        "count_young" => {
            let number = Box::leak(Box::new(0_u32));
            let place = number as *mut u32 as usize;
            say(&format!("{place:#x}\0"));
            let write = move || {
                for _ in 0..200 {
                    // SAFETY: the number lives for ever, and nobody else uses it.
                    unsafe { (place as *mut u32).write_volatile(1) }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            };
            // About when the test has read the address.
            std::thread::sleep(std::time::Duration::from_millis(5));
            std::thread::spawn(write).join().unwrap();
            6
        }
        // Each time another thread changes the number.
        "count_apart" => {
            let number = Box::leak(Box::new(0_u32));
            let place = number as *mut u32 as usize;
            say(&format!("{place:#x}\0"));
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                let add = move || {
                    // SAFETY: the number lives for ever, and only one thread runs at a time.
                    unsafe { *(place as *mut u32) += 3 }
                };
                std::thread::spawn(add).join().unwrap();
            }
            6
        }
        // It counts in a file, so that others see whether it still runs.
        "count_outside" => {
            let path = std::env::args().nth(2).unwrap_or_default();
            for number in 1_u32.. {
                let text = double_it(number).to_string();
                if std::fs::write(&path, text).is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            7
        }
        "wait" => loop {
            std::thread::sleep(std::time::Duration::from_millis(5));
        },
        "child" => {
            let own = std::env::current_exe().unwrap();
            let mut child = std::process::Command::new(own).arg("wait").spawn().unwrap();
            say(&format!("child {}\0", child.id()));
            let _ = child.wait();
            0
        }
        "panic" => {
            let caught = std::panic::catch_unwind(|| panic!("invented"));
            u32::from(caught.is_err()) * 9
        }
        _ => 3,
    };
    std::process::exit(code as i32);
}

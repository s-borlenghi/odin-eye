//! What a few harmless functions of Windows and of the C library do. Only those are here whose behaviour is certain and
//! that reach nothing outside: memory, texts, and the last error.

use super::memory::{Access, Reason};
use super::{Argument, Fault, Machine, NOT_FILLED, Stop};
use crate::analysis::{Program, count_arguments};
use crate::pe::{Format, Kind};

/// More than this is never copied in one step.
const MOST_BYTES: u64 = 0x10_0000;
/// Where the last error of the C library is in the thread's own data. No program looks there itself.
const C_ERROR: u64 = 0x800;
/// How many arguments are shown if nobody knows how many there are.
const SHOWN_ARGUMENTS: u8 = 4;
const OWN_PROCESS: u64 = u64::MAX;
const OWN_THREAD: u64 = u64::MAX - 1;
/// `HeapAlloc` and `LocalAlloc` are asked for memory that is zero.
const HEAP_ZERO: u64 = 8;
const LOCAL_ZERO: u64 = 0x40;

pub enum Answer {
    /// `None` if the function gives nothing back.
    Result(Option<u64>),
    Stop(Stop),
}

/// How many bytes of arguments a function of a 32-bit program removes from the stack itself.
pub fn bytes_taken(format: Format, name: &str) -> u64 {
    if format == Format::Linux {
        return 0;
    }
    count_arguments(format, name).map_or(0, |count| u64::from(count) * 4)
}

impl Machine {
    /// Does what a Windows function would do, if that is known.
    pub(super) fn ask_windows(&mut self, program: &Program, name: &str) -> Result<Answer, Fault> {
        // Most functions have fewer, and then the place can be outside of the stack.
        let mut get = |place| self.argument(program, place).unwrap_or(0);
        let (a, b, c, d) = (get(0), get(1), get(2), get(3));
        // Newer programs get the same functions from another library, with this before the name.
        let short = name.strip_prefix("_o_").unwrap_or(name);
        let result = match short {
            "GetLastError" => self.last_error(program)?,
            "SetLastError" => {
                let address = self.last_error_address();
                self.memory
                    .write(program, address, &(a as u32).to_le_bytes())?;
                return Ok(Answer::Result(None));
            }
            "GetCurrentProcess" => OWN_PROCESS,
            "GetCurrentThread" => OWN_THREAD,
            "GetProcessHeap" => self.arena,
            "HeapAlloc" => self.new_block(c, b & HEAP_ZERO != 0)?,
            "HeapFree" => self.free_block(c, 1)?,
            "HeapSize" => self.block_size(c),
            "HeapReAlloc" => self.resize_block(program, c, d, b & HEAP_ZERO != 0)?,
            "LocalAlloc" | "GlobalAlloc" => self.new_block(b, a & LOCAL_ZERO != 0)?,
            "LocalFree" | "GlobalFree" => self.free_block(a, 0)?,
            "malloc" | "_malloc_base" | "??2@YAPEAX_K@Z" | "??_U@YAPEAX_K@Z" | "??2@YAPAXI@Z"
            | "??_U@YAPAXI@Z" | "operator new" | "operator new[]" => self.new_block(a, false)?,
            "calloc" | "_calloc_base" => match a.checked_mul(b) {
                Some(size) => self.new_block(size, true)?,
                None => 0,
            },
            "realloc" => self.resize_block(program, a, b, false)?,
            "free" | "_free_base" | "??3@YAXPEAX@Z" | "??3@YAXPEAX_K@Z" | "??_V@YAXPEAX@Z"
            | "??3@YAXPAX@Z" | "??3@YAXPAXI@Z" | "??_V@YAXPAX@Z" | "operator delete"
            | "operator delete[]" => {
                self.free_block(a, 0)?;
                return Ok(Answer::Result(None));
            }
            "memcpy" | "memmove" | "RtlMoveMemory" | "RtlCopyMemory" | "__memcpy_chk"
            | "__memmove_chk" => {
                let bytes = self.read_bytes(program, b, c)?;
                self.memory.write(program, a, &bytes)?;
                a
            }
            "mempcpy" => {
                let bytes = self.read_bytes(program, b, c)?;
                self.memory.write(program, a, &bytes)?;
                a.wrapping_add(c)
            }
            "memset" | "RtlFillMemory" | "__memset_chk" => {
                // The one of Windows has its last two arguments the other way round.
                let (byte, size) = match short {
                    "RtlFillMemory" => (c, b),
                    _ => (b, c),
                };
                self.fill(program, a, byte as u8, size)?;
                a
            }
            "RtlZeroMemory" => {
                self.fill(program, a, 0, b)?;
                a
            }
            "memcmp" | "bcmp" => {
                let (first, second) = (
                    self.read_bytes(program, a, c)?,
                    self.read_bytes(program, b, c)?,
                );
                as_number(first.cmp(&second))
            }
            "strlen" => self.letters(program, a, 1)?.len() as u64,
            "wcslen" => self.letters(program, a, 2)?.len() as u64,
            // These two forgive a missing text.
            "lstrlenA" | "lstrlenW" if a == 0 => 0,
            "lstrlenA" => self.letters(program, a, 1)?.len() as u64,
            "lstrlenW" => self.letters(program, a, 2)?.len() as u64,
            "strcmp" | "wcscmp" => {
                let size = if short == "strcmp" { 1 } else { 2 };
                let (first, second) = (
                    self.letters(program, a, size)?,
                    self.letters(program, b, size)?,
                );
                as_number(first.cmp(&second))
            }
            // Nobody else uses the memory, so there is nothing to wait for.
            "EnterCriticalSection"
            | "LeaveCriticalSection"
            | "InitializeCriticalSection"
            | "DeleteCriticalSection"
            | "AcquireSRWLockExclusive"
            | "ReleaseSRWLockExclusive"
            | "AcquireSRWLockShared"
            | "ReleaseSRWLockShared"
            | "InitializeSRWLock"
            | "Sleep" => {
                return Ok(Answer::Result(None));
            }
            "InitializeCriticalSectionAndSpinCount" | "InitializeCriticalSectionEx" => 1,
            "EncodePointer" | "DecodePointer" => a,
            "ExitProcess" | "exit" | "_exit" | "ExitThread" | "FatalExit" => {
                return Ok(Answer::Stop(Stop::Exit {
                    code: a as u32 as u64,
                }));
            }
            "TerminateProcess" if a == self.cut(OWN_PROCESS) => {
                return Ok(Answer::Stop(Stop::Exit {
                    code: b as u32 as u64,
                }));
            }
            "__errno_location" => self.registers.thread + C_ERROR,
            "abort" | "__stack_chk_fail" | "__assert_fail" | "terminate" | "RaiseException"
            | "_CxxThrowException" | "RtlFailFast" => {
                return Err(Fault::Exception);
            }
            _ => {
                let count = count_arguments(program.header.format, name);
                let places = 0..count.unwrap_or(SHOWN_ARGUMENTS).into();
                let arguments = places.map(|place| self.argument(program, place));
                return Ok(Answer::Stop(Stop::Question {
                    name: name.to_string(),
                    arguments: arguments.collect::<Result<_, _>>()?,
                    is_known: count.is_some(),
                }));
            }
        };
        Ok(Answer::Result(Some(result)))
    }

    fn last_error_address(&self) -> u64 {
        self.registers.thread
            + if self.kind == Kind::Bits64 {
                0x68
            } else {
                0x34
            }
    }

    fn last_error(&mut self, program: &Program) -> Result<u64, Fault> {
        self.read_number(program, self.last_error_address(), 4)
    }

    fn new_block(&mut self, size: u64, is_zero: bool) -> Result<u64, Fault> {
        // So much is never there. Windows says so by giving back 0.
        let most = if self.kind == Kind::Bits64 {
            1 << 47
        } else {
            1 << 31
        };
        if size >= most {
            return Ok(0);
        }
        self.ask_for_memory(size, if is_zero { 0 } else { NOT_FILLED })
    }

    fn block_size(&self, start: u64) -> u64 {
        let block = self
            .memory
            .block(start)
            .filter(|block| !block.is_given_back);
        block.map_or(OWN_PROCESS, |block| block.size)
    }

    /// Nothing happens for 0. An address that does not belong to a block is a crash, also one that
    /// was given back before.
    fn free_block(&mut self, start: u64, result: u64) -> Result<u64, Fault> {
        if start == 0 {
            return Ok(result);
        }
        let reason = match self.memory.block(start) {
            Some(block) if block.is_given_back => Reason::GivenBack,
            Some(_) => {
                self.memory.give_back(start);
                return Ok(result);
            }
            None => Reason::Nothing,
        };
        Err(Fault::Memory {
            address: start,
            access: Access::Write,
            reason,
        })
    }

    fn resize_block(
        &mut self,
        program: &Program,
        old: u64,
        size: u64,
        is_zero: bool,
    ) -> Result<u64, Fault> {
        let new = self.new_block(size, is_zero)?;
        if old != 0 {
            let count = self
                .memory
                .block(old)
                .map_or(0, |block| block.size.min(size));
            let bytes = self.read_bytes(program, old, count)?;
            self.memory.write(program, new, &bytes)?;
            self.free_block(old, 0)?;
        }
        Ok(new)
    }

    fn fill(&mut self, program: &Program, address: u64, byte: u8, size: u64) -> Result<(), Fault> {
        self.check_size(address, size, Access::Write)?;
        self.memory
            .write(program, address, &vec![byte; size as usize])
    }

    /// Too many bytes are mostly a mistake of the program, and then the memory ends before them.
    fn check_size(&self, address: u64, size: u64, access: Access) -> Result<(), Fault> {
        self.memory.check(address, size as usize, access)?;
        match size > MOST_BYTES {
            true => Err(Fault::TooMuchMemory),
            false => Ok(()),
        }
    }

    fn read_bytes(&mut self, program: &Program, address: u64, size: u64) -> Result<Vec<u8>, Fault> {
        self.check_size(address, size, Access::Read)?;
        let mut bytes = vec![0; size as usize];
        self.memory.read(program, address, &mut bytes)?;
        Ok(bytes)
    }

    /// The letters of a text until its end, with so many bytes each.
    fn letters(&mut self, program: &Program, address: u64, size: usize) -> Result<Vec<u64>, Fault> {
        let mut letters = Vec::new();
        for place in 0..MOST_BYTES {
            let address = self.cut(address.wrapping_add(place * size as u64));
            match self.read_number(program, address, size)? {
                0 => return Ok(letters),
                letter => letters.push(letter),
            }
        }
        Err(Fault::TooMuchMemory)
    }
}

/// -1, 0 or 1 in 32 bits.
fn as_number(order: std::cmp::Ordering) -> u64 {
    (order as i32 as u32).into()
}

impl std::str::FromStr for Argument {
    type Err = ();

    /// A number such as `12`, `-1` or `0x1f`, a text such as `"abc"`, or `L"abc"` with two bytes
    /// for each letter.
    fn from_str(text: &str) -> Result<Argument, ()> {
        let text = text.trim();
        let inside = |text: &str| Some(text.strip_prefix('"')?.strip_suffix('"')?.to_string());
        if let Some(text) = inside(text) {
            return Ok(Argument::Text(text));
        }
        if let Some(text) = text.strip_prefix('L').and_then(inside) {
            return Ok(Argument::WideText(text));
        }
        let (is_negative, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let hex = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"));
        let (digits, base) = hex.map_or((digits, 10), |digits| (digits, 16));
        if !digits.starts_with(|letter: char| letter.is_ascii_hexdigit()) {
            return Err(());
        }
        let number = u64::from_str_radix(digits, base).map_err(|_| ())?;
        Ok(Argument::Number(if is_negative {
            number.wrapping_neg()
        } else {
            number
        }))
    }
}

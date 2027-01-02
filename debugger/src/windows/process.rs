//! Safe wrappers around the functions of Windows: starting a program, its memory and its threads.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::*;

use crate::frames::{Memory, Table};
use crate::{MOST_WATCHED, Module, Process, Registers, Start, Watch};

const LONGEST_PATH: usize = 32_768;
const PAGE: u64 = 4096;
/// Control, whole numbers, segments and decimals: `CONTEXT_FULL` for 64-bit programs.
const ALL_64: u32 = 0x10_000F;
/// The same for 32-bit ones, and the decimals of SSE.
const ALL_32: u32 = 0x1_002F;
/// Only the registers that watch memory, for 64-bit and 32-bit programs.
const WATCH_64: u32 = 0x10_0010;
const WATCH_32: u32 = 0x1_0010;
/// Where `xmm0` is in the extended registers of 32-bit programs.
const FIRST_XMM: usize = 160;

/// Closes itself.
pub struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: the handle belongs to this value alone.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Windows wants this at a multiple of 16.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// A program that was started, before its first instruction, or one that was joined.
pub struct Started {
    pub process: Handle,
    pub id: u32,
    /// Closing it ends the program and everything that it has started. One that was joined has none.
    _job: Option<Handle>,
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn last_error(what: &str) -> String {
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) {
        return "This program needs the rights of an administrator. Start Odin Eye as administrator to debug it.".to_string();
    }
    format!("{what}{error}")
}

/// Starts a program for debugging, with a window of its own if it writes text.
pub fn start(start: &Start) -> Result<Started, String> {
    let path = wide(start.path.as_os_str());
    let mut line = OsString::from("\"");
    line.push(&start.path);
    line.push("\"");
    if !start.arguments.trim().is_empty() {
        line.push(" ");
        line.push(start.arguments.trim());
    }
    let mut line = wide(&line);
    let folder = start.path.parent().filter(|f| !f.as_os_str().is_empty());
    let folder = folder.map(|folder| wide(folder.as_os_str()));

    // SAFETY: all texts end with a zero and live until the call is over. The structures are filled
    // as their descriptions say, and zero is a good value for the rest.
    unsafe {
        let job = Handle(CreateJobObjectW(null(), null()));
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let is_limited = !job.0.is_null()
            && SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ) != 0;
        if !is_limited {
            return Err(last_error("The program cannot be kept under control: "));
        }
        let mut about: STARTUPINFOW = std::mem::zeroed();
        about.cb = size_of_val(&about) as u32;
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        // It waits until it is in the job. So nothing that it starts can escape from there.
        let window = match start.has_no_window {
            true => CREATE_NO_WINDOW,
            false => CREATE_NEW_CONSOLE,
        };
        let flags = DEBUG_ONLY_THIS_PROCESS | CREATE_SUSPENDED | window;
        let is_made = CreateProcessW(
            path.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            flags,
            null(),
            folder.as_ref().map_or(null(), |folder| folder.as_ptr()),
            &about,
            &mut made,
        );
        if is_made == 0 {
            return Err(last_error("The program cannot be started: "));
        }
        let (process, thread) = (Handle(made.hProcess), Handle(made.hThread));
        if AssignProcessToJobObject(job.0, process.0) == 0 {
            let problem = last_error("The program cannot be kept under control: ");
            TerminateProcess(process.0, 1);
            return Err(problem);
        }
        ResumeThread(thread.0);
        Ok(Started {
            process,
            id: made.dwProcessId,
            _job: Some(job),
        })
    }
}

/// Becomes the debugger of a program that runs already.
pub fn join(id: u32) -> Result<Started, String> {
    // SAFETY: Windows checks the number. The handle is closed by its owner.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_ALL_ACCESS, 0, id));
        if process.0.is_null() || DebugActiveProcess(id) == 0 {
            return Err(last_error("The program cannot be joined: "));
        }
        // It was there before the debugger, and it stays when the debugger is gone.
        DebugSetProcessKillOnExit(0);
        Ok(Started {
            process,
            id,
            _job: None,
        })
    }
}

/// Stops being the debugger of a program. It goes on.
pub fn leave(id: u32) {
    // SAFETY: a wrong number is only refused.
    unsafe { DebugActiveProcessStop(id) };
}

/// Programs that do not want to be opened are left out.
pub fn processes() -> Vec<Process> {
    let mut all = Vec::new();
    // SAFETY: the structures have the size that they say, texts are as long as they say, and the
    // handles close themselves.
    unsafe {
        let list = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of_val(&entry) as u32;
        let mut is_there = Process32FirstW(list.0, &mut entry) != 0;
        while is_there {
            let id = entry.th32ProcessID;
            let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id));
            let mut text = vec![0; LONGEST_PATH];
            let mut length = LONGEST_PATH as u32;
            if id != std::process::id()
                && !process.0.is_null()
                && QueryFullProcessImageNameW(process.0, 0, text.as_mut_ptr(), &mut length) != 0
            {
                let path = OsString::from_wide(text.get(..length as usize).unwrap_or_default());
                all.push(Process {
                    id,
                    path: path.into(),
                });
            }
            is_there = Process32NextW(list.0, &mut entry) != 0;
        }
    }
    all
}

/// The path of an open file, without the `\\?\` in front of it.
pub fn path_of(file: HANDLE) -> PathBuf {
    if file.is_null() {
        return PathBuf::new();
    }
    let mut text = vec![0; LONGEST_PATH];
    // SAFETY: the text is as long as it says.
    let length =
        unsafe { GetFinalPathNameByHandleW(file, text.as_mut_ptr(), LONGEST_PATH as u32, 0) };
    let path = OsString::from_wide(text.get(..length as usize).unwrap_or_default());
    let path = PathBuf::from(path);
    match path.to_str().and_then(|path| path.strip_prefix(r"\\?\")) {
        Some(short) if Path::new(short).has_root() && !short.starts_with("UNC") => short.into(),
        _ => path,
    }
}

/// The program that is debugged, as others see it.
pub struct Target {
    pub process: HANDLE,
    pub is_64_bit: bool,
    pub modules: Vec<Module>,
    pub threads: BTreeMap<u32, HANDLE>,
    /// Where breakpoints are, and the bytes that were there.
    pub patches: BTreeMap<u64, u8>,
    /// The tables of functions that were needed already, by the start of their file.
    tables: RefCell<BTreeMap<u64, Table>>,
}

impl Memory for Target {
    fn read(&self, address: u64, bytes: &mut [u8]) -> bool {
        let mut count = 0;
        // SAFETY: Windows checks the address in the other program. The bytes are as many as said.
        let is_read = unsafe {
            ReadProcessMemory(
                self.process,
                address as *const c_void,
                bytes.as_mut_ptr().cast(),
                bytes.len(),
                &mut count,
            )
        };
        if is_read == 0 || count != bytes.len() {
            return false;
        }
        let end = address.saturating_add(bytes.len() as u64);
        for (&place, &old) in self.patches.range(address..end) {
            bytes[(place - address) as usize] = old;
        }
        true
    }

    fn table_around(&self, address: u64) -> Option<Table> {
        let module = self.module_around(address)?;
        if let Some(&table) = self.tables.borrow().get(&module.base) {
            return Some(table);
        }
        let (first, size) = self.directory(module.base, 3).unwrap_or_default();
        let table = Table {
            base: module.base,
            first: module.base + u64::from(first),
            count: if self.is_64_bit { size / 12 } else { 0 },
        };
        self.tables.borrow_mut().insert(module.base, table);
        Some(table)
    }
}

impl Target {
    pub fn new(process: HANDLE) -> Target {
        let mut is_32_bit = 0;
        // SAFETY: the handle is open and the answer has a place.
        unsafe { IsWow64Process(process, &mut is_32_bit) };
        Target {
            process,
            is_64_bit: is_32_bit == 0,
            modules: Vec::new(),
            threads: BTreeMap::new(),
            patches: BTreeMap::new(),
            tables: RefCell::default(),
        }
    }

    pub fn module_around(&self, address: u64) -> Option<&Module> {
        let mut modules = self.modules.iter();
        modules.find(|m| (m.base..m.base + u64::from(m.size)).contains(&address))
    }

    pub fn add_module(&mut self, base: u64, path: PathBuf) {
        let size = self.header(base).and_then(|at| self.number(at + 80, 4));
        self.modules.push(Module {
            base,
            size: size.unwrap_or(0) as u32,
            path,
        });
    }

    pub fn remove_module(&mut self, base: u64) {
        self.modules.retain(|module| module.base != base);
        self.tables.borrow_mut().remove(&base);
        let modules = &self.modules;
        let is_loaded = |place: u64| {
            let mut modules = modules.iter();
            modules.any(|m| (m.base..m.base + u64::from(m.size)).contains(&place))
        };
        self.patches.retain(|&place, _| is_loaded(place));
    }

    fn header(&self, base: u64) -> Option<u64> {
        Some(base + self.number(base + 0x3C, 4)?)
    }

    /// Address and size of one of the lists in the header of a file in memory.
    fn directory(&self, base: u64, number: u64) -> Option<(u32, u32)> {
        let header = self.header(base)?;
        // The optional header of 64-bit files is 16 bytes longer before the lists.
        let first = match self.number(header + 24, 2)? {
            0x20B => header + 24 + 112,
            _ => header + 24 + 96,
        };
        let place = first + number * 8;
        let (address, size) = (self.number(place, 4)?, self.number(place + 4, 4)?);
        Some((address as u32, size as u32))
    }

    /// The functions that the program runs before its first instruction. Harmful programs like to
    /// hide there.
    pub fn early_functions(&self, base: u64) -> Vec<u64> {
        const MOST: u64 = 64;
        let size = if self.is_64_bit { 8 } else { 4 };
        let list = self.directory(base, 9).filter(|list| list.0 != 0);
        let list =
            list.and_then(|list| self.number(base + u64::from(list.0) + 3 * size, size as usize));
        let Some(list) = list.filter(|&list| list != 0) else {
            return Vec::new();
        };
        let places = (0..MOST)
            .map_while(|place| self.number(list.wrapping_add(place * size), size as usize));
        places.take_while(|&place| place != 0).collect()
    }

    /// As much of the memory as can be read, without gaps.
    pub fn read_most(&self, address: u64, size: usize) -> Vec<u8> {
        let mut found = Vec::new();
        while found.len() < size {
            let Some(place) = address.checked_add(found.len() as u64) else {
                break;
            };
            let rest = (PAGE - place % PAGE).min((size - found.len()) as u64);
            let mut bytes = vec![0; rest as usize];
            if !self.read(place, &mut bytes) {
                break;
            }
            found.append(&mut bytes);
        }
        found
    }

    /// Writes bytes, also where the program itself may not.
    fn write_raw(&self, address: u64, bytes: &[u8]) -> bool {
        let place = address as *const c_void;
        let mut old = 0;
        let mut count = 0;
        // SAFETY: all of this happens in the memory of the other program, and Windows checks it.
        unsafe {
            let is_open = VirtualProtectEx(
                self.process,
                place,
                bytes.len(),
                PAGE_EXECUTE_READWRITE,
                &mut old,
            );
            let is_written = WriteProcessMemory(
                self.process,
                place,
                bytes.as_ptr().cast(),
                bytes.len(),
                &mut count,
            );
            if is_open != 0 {
                VirtualProtectEx(self.process, place, bytes.len(), old, &mut old);
            }
            FlushInstructionCache(self.process, place, bytes.len());
            is_written != 0 && count == bytes.len()
        }
    }

    /// Writes bytes for the user. Breakpoints stay.
    pub fn write(&mut self, address: u64, bytes: &[u8]) -> bool {
        let mut new = bytes.to_vec();
        let end = address.saturating_add(bytes.len() as u64);
        for (&place, _) in self.patches.range(address..end) {
            new[(place - address) as usize] = BREAK;
        }
        if !self.write_raw(address, &new) {
            return false;
        }
        for (&place, old) in self.patches.range_mut(address..end) {
            *old = bytes[(place - address) as usize];
        }
        true
    }

    /// The areas of memory that the program itself may change: their addresses and sizes.
    pub fn changeable(&self) -> Vec<(u64, u64)> {
        const CAN_CHANGE: u32 =
            PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
        let mut areas = Vec::new();
        let mut place = 0_u64;
        loop {
            // SAFETY: zero is a good value for the answer, and it has the size that is said.
            let area = unsafe {
                let mut area: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
                let size = size_of::<MEMORY_BASIC_INFORMATION>();
                let count = VirtualQueryEx(self.process, place as *const c_void, &mut area, size);
                (count != 0).then_some(area)
            };
            let Some(area) = area.filter(|area| area.RegionSize > 0) else {
                return areas;
            };
            let (start, size) = (area.BaseAddress as u64, area.RegionSize as u64);
            // Touching a guard page would change what the program sees.
            if area.State == MEM_COMMIT
                && area.Protect & CAN_CHANGE != 0
                && area.Protect & PAGE_GUARD == 0
            {
                areas.push((start, size));
            }
            let Some(next) = start.checked_add(size).filter(|&next| next > place) else {
                return areas;
            };
            place = next;
        }
    }

    /// Writes only if something else stands there, and only where the program itself may.
    pub fn hold_value(&self, address: u64, bytes: &[u8]) {
        let mut now = vec![0; bytes.len()];
        if !self.read(address, &mut now) || now == bytes {
            return;
        }
        // SAFETY: Windows checks the address in the other program. The bytes are as many as said.
        unsafe {
            WriteProcessMemory(
                self.process,
                address as *const c_void,
                bytes.as_ptr().cast(),
                bytes.len(),
                std::ptr::null_mut(),
            )
        };
    }

    /// Puts the instruction there that calls the debugger.
    pub fn patch(&mut self, address: u64) -> bool {
        if self.patches.contains_key(&address) {
            return true;
        }
        let mut old = [0];
        if !self.read(address, &mut old) || !self.write_raw(address, &[BREAK]) {
            return false;
        }
        self.patches.insert(address, old[0]);
        true
    }

    pub fn unpatch(&mut self, address: u64) {
        if let Some(old) = self.patches.remove(&address) {
            self.write_raw(address, &[old]);
        }
    }

    /// Lets the program see that nobody debugs it, in the place where programs look.
    /// `block`: what Windows keeps about its first thread.
    pub fn hide(&self, block: u64) {
        // The 32-bit half of Windows has its own, two pages later.
        let places = [(block + 0x60, 8, 0xBC), (block + 2 * PAGE + 0x30, 4, 0x68)];
        let count = if self.is_64_bit { 1 } else { 2 };
        for (place, size, checks) in places.into_iter().take(count) {
            let Some(about) = self.number(place, size) else {
                continue;
            };
            self.write_raw(about + 2, &[0]);
            // Windows also checks the memory of debugged programs more strictly, and says so here.
            if let Some(flags) = self.number(about + checks, 4) {
                self.write_raw(about + checks, &((flags & !0x70) as u32).to_le_bytes());
            }
        }
    }

    pub fn registers(&self, thread: u32) -> Option<Registers> {
        let &handle = self.threads.get(&thread)?;
        // SAFETY: the handle is open, and the structures are as large as Windows wants them.
        unsafe {
            if self.is_64_bit {
                let c = context_64(handle)?.0;
                let decimals = c.Anonymous.FltSave.XmmRegisters;
                return Some(Registers {
                    general: [
                        c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10,
                        c.R11, c.R12, c.R13, c.R14, c.R15,
                    ],
                    next: c.Rip,
                    flags: c.EFlags.into(),
                    decimals: decimals.map(|d| u128::from(d.High as u64) << 64 | u128::from(d.Low)),
                });
            }
            let c = context_32(handle)?;
            let mut registers = Registers {
                next: c.Eip.into(),
                flags: c.EFlags.into(),
                ..Registers::default()
            };
            let general = [c.Eax, c.Ecx, c.Edx, c.Ebx, c.Esp, c.Ebp, c.Esi, c.Edi];
            for (to, from) in registers.general.iter_mut().zip(general) {
                *to = from.into();
            }
            let (decimals, _) = c.ExtendedRegisters[FIRST_XMM..].as_chunks::<16>();
            for (to, from) in registers.decimals.iter_mut().zip(decimals).take(8) {
                *to = u128::from_le_bytes(*from);
            }
            Some(registers)
        }
    }

    /// Changes the whole numbers, the next instruction and the flags of a thread.
    pub fn set_registers(&self, thread: u32, new: &Registers) -> bool {
        let Some(&handle) = self.threads.get(&thread) else {
            return false;
        };
        // SAFETY: as above.
        unsafe {
            if self.is_64_bit {
                let Some(mut context) = context_64(handle) else {
                    return false;
                };
                let c = &mut context.0;
                [
                    c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10,
                    c.R11, c.R12, c.R13, c.R14, c.R15,
                ] = new.general;
                c.Rip = new.next;
                c.EFlags = new.flags as u32;
                return SetThreadContext(handle, c) != 0;
            }
            let Some(mut c) = context_32(handle) else {
                return false;
            };
            let low = |place: usize| new.general[place] as u32;
            (c.Eax, c.Ecx, c.Edx, c.Ebx) = (low(0), low(1), low(2), low(3));
            (c.Esp, c.Ebp, c.Esi, c.Edi) = (low(4), low(5), low(6), low(7));
            c.Eip = new.next as u32;
            c.EFlags = new.flags as u32;
            Wow64SetThreadContext(handle, &c) != 0
        }
    }

    /// Tells the processor which places a thread watches. The thread must stand still.
    pub fn set_watches(&self, thread: u32, watches: &[Option<Watch>; MOST_WATCHED]) -> bool {
        let Some(&handle) = self.threads.get(&thread) else {
            return false;
        };
        let mut places = [0; MOST_WATCHED];
        let mut control = 0_u64;
        for (slot, watch) in watches.iter().enumerate() {
            let Some(watch) = watch else {
                continue;
            };
            places[slot] = watch.address;
            let access = if watch.is_read_too { 0b11 } else { 0b01 };
            let size = match watch.size {
                1 => 0b00,
                2 => 0b01,
                4 => 0b11,
                _ => 0b10,
            };
            control |= 1 << (slot * 2) | (size << 2 | access) << (16 + slot * 4);
        }
        // What the processor says about the last instruction stays: its report can still come.
        // SAFETY: the handle is open, the structures are as large as Windows wants them, and zero
        // is a good value for all of it. Only the registers that are named are changed.
        unsafe {
            if self.is_64_bit {
                let mut context = Aligned(std::mem::zeroed());
                let c = &mut context.0;
                c.ContextFlags = WATCH_64;
                GetThreadContext(handle, c);
                [c.Dr0, c.Dr1, c.Dr2, c.Dr3] = places;
                c.Dr7 = control;
                return SetThreadContext(handle, c) != 0;
            }
            let mut c: WOW64_CONTEXT = std::mem::zeroed();
            c.ContextFlags = WATCH_32;
            Wow64GetThreadContext(handle, &mut c);
            [c.Dr0, c.Dr1, c.Dr2, c.Dr3] = places.map(|place| place as u32);
            c.Dr7 = control as u32;
            Wow64SetThreadContext(handle, &c) != 0
        }
    }

    /// One bit for each watched place that the last instruction has used.
    pub fn used_watches(&self, thread: u32) -> u8 {
        let Some(&handle) = self.threads.get(&thread) else {
            return 0;
        };
        // SAFETY: as above.
        let all = unsafe {
            if self.is_64_bit {
                let mut context = Aligned(std::mem::zeroed());
                context.0.ContextFlags = WATCH_64;
                GetThreadContext(handle, &mut context.0);
                context.0.Dr6
            } else {
                let mut c: WOW64_CONTEXT = std::mem::zeroed();
                c.ContextFlags = WATCH_32;
                Wow64GetThreadContext(handle, &mut c);
                c.Dr6.into()
            }
        };
        (all & 0xF) as u8
    }

    /// Lets all threads but one wait, or go on again.
    pub fn hold_others(&self, except: Option<u32>, is_held: bool) {
        for &id in self.threads.keys().filter(|&&id| Some(id) != except) {
            self.hold(id, is_held);
        }
    }

    pub fn hold(&self, thread: u32, is_held: bool) {
        if let Some(&handle) = self.threads.get(&thread) {
            // SAFETY: the handle is open until its thread has ended.
            unsafe {
                match is_held {
                    true => SuspendThread(handle),
                    false => ResumeThread(handle),
                }
            };
        }
    }
}

/// The instruction `int3`.
pub const BREAK: u8 = 0xCC;

unsafe fn context_64(thread: HANDLE) -> Option<Aligned> {
    // SAFETY: zero is a good value for all of it, and the caller's handle is open.
    unsafe {
        let mut context = Aligned(std::mem::zeroed());
        context.0.ContextFlags = ALL_64;
        (GetThreadContext(thread, &mut context.0) != 0).then_some(context)
    }
}

unsafe fn context_32(thread: HANDLE) -> Option<WOW64_CONTEXT> {
    // SAFETY: as above.
    unsafe {
        let mut context: WOW64_CONTEXT = std::mem::zeroed();
        context.ContextFlags = ALL_32;
        (Wow64GetThreadContext(thread, &mut context) != 0).then_some(context)
    }
}

/// Waits for the next event, but not longer than some milliseconds.
pub fn next_event(most: u32) -> Option<DEBUG_EVENT> {
    // SAFETY: the event has a place, and zero is a good value for it.
    unsafe {
        let mut event: DEBUG_EVENT = std::mem::zeroed();
        (WaitForDebugEventEx(&mut event, most) != 0).then_some(event)
    }
}

/// The program goes on after an event. `is_handled`: the program does not hear of it.
pub fn go_on(event: (u32, u32), is_handled: bool) {
    let status = match is_handled {
        true => DBG_CONTINUE,
        false => DBG_EXCEPTION_NOT_HANDLED,
    };
    // SAFETY: wrong numbers are only refused.
    unsafe { ContinueDebugEvent(event.0, event.1, status) };
}

pub fn end(process: HANDLE) {
    // SAFETY: a closed handle is only refused.
    unsafe { TerminateProcess(process, 1) };
}

pub fn close(handle: HANDLE) {
    drop(Handle(handle));
}

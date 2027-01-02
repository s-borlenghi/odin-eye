//! Points out what is unusual about a program, and why it matters.
//!
//! A sign is a reason to look closer, never a proof: honest programs use the same functions.

use std::collections::HashSet;

use super::packed::{find_extra_data, find_packers, is_filled_later};
use crate::analysis::Program;
use crate::pe::{Format, Function, Section, belongs_to_file};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub enum Level {
    Note,
    Look,
    Warning,
}

#[derive(Debug)]
pub struct Sign {
    pub level: Level,
    pub title: &'static str,
    pub reason: &'static str,
    /// What was found, for example the names of functions.
    pub found: Vec<String>,
}

/// A group of functions that together allow something.
struct Rule {
    level: Level,
    title: &'static str,
    reason: &'static str,
    /// Without the `A` or `W` at the end that Windows adds for texts.
    /// One of each group must be there.
    groups: &'static [&'static [&'static str]],
}

/// Functions that write to the memory of another program.
const MEMORY_WRITERS: &[&str] = &["WriteProcessMemory", "NtWriteVirtualMemory"];

const RULES: &[Rule] = &[
    Rule {
        level: Level::Warning,
        title: "Can put code into other programs",
        reason: "These functions together write to the memory of another program and start code there. Debuggers do this too, but so does malware that hides in other programs.",
        groups: &[
            MEMORY_WRITERS,
            &[
                "CreateRemoteThread",
                "CreateRemoteThreadEx",
                "NtCreateThreadEx",
                "RtlCreateUserThread",
                "QueueUserAPC",
                "NtQueueApcThread",
                "SetThreadContext",
                "NtSetContextThread",
            ],
        ],
    },
    Rule {
        level: Level::Look,
        title: "Can write to the memory of other programs",
        reason: "Debuggers and tools that change games need this. It is also the first step to put code into another program.",
        groups: &[MEMORY_WRITERS],
    },
    Rule {
        level: Level::Look,
        title: "Can watch the keyboard",
        reason: "Reading the keys of all windows is needed for shortcuts, and for stealing passwords.",
        groups: &[&[
            "SetWindowsHookEx",
            "GetAsyncKeyState",
            "GetRawInputData",
            "RegisterRawInputDevices",
        ]],
    },
    Rule {
        level: Level::Look,
        title: "Looks for a debugger",
        reason: "Programs that do not want to be studied check whether someone is watching them.",
        groups: &[&[
            "CheckRemoteDebuggerPresent",
            "NtQueryInformationProcess",
            "NtSetInformationThread",
        ]],
    },
    Rule {
        level: Level::Look,
        title: "Can start with Windows or as a service",
        reason: "Services run in the background and come back after a restart.",
        groups: &[&["CreateService", "StartService", "ChangeServiceConfig"]],
    },
    Rule {
        level: Level::Look,
        title: "Can take more rights",
        reason: "Changing its own rights lets a program do what the user normally cannot.",
        groups: &[&[
            "AdjustTokenPrivileges",
            "ImpersonateLoggedOnUser",
            "DuplicateTokenEx",
            "CreateProcessWithToken",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Writes messages for a debugger",
        reason: "Programmers read these messages while they test. Very common, and mostly harmless.",
        groups: &[&["OutputDebugString"]],
    },
    Rule {
        level: Level::Note,
        title: "Uses the network",
        reason: "It can send and receive data. Look in the texts for addresses.",
        groups: &[&[
            "InternetOpen",
            "InternetOpenUrl",
            "HttpSendRequest",
            "WinHttpOpen",
            "WinHttpSendRequest",
            "URLDownloadToFile",
            "WSAStartup",
            "WSASocket",
            "connect",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Encrypts or decrypts",
        reason: "Normal for safe connections. Together with going through all files it can mean ransomware.",
        groups: &[&[
            "CryptEncrypt",
            "CryptDecrypt",
            "BCryptEncrypt",
            "BCryptDecrypt",
            "CryptProtectData",
            "CryptUnprotectData",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Can start other programs",
        reason: "Look in the texts for the commands that it runs.",
        groups: &[&["CreateProcess", "ShellExecute", "ShellExecuteEx", "WinExec"]],
    },
    Rule {
        level: Level::Note,
        title: "Changes the registry",
        reason: "Settings are stored there, and also what starts with Windows.",
        groups: &[&[
            "RegSetValue",
            "RegSetValueEx",
            "RegCreateKeyEx",
            "RegDeleteKey",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Looks for functions while it runs",
        reason: "The import list may not show everything that it uses.",
        groups: &[&["GetProcAddress", "LdrGetProcedureAddress"]],
    },
];

/// The same for programs for Linux.
const LINUX_RULES: &[Rule] = &[
    Rule {
        level: Level::Look,
        title: "Can watch or change other programs",
        reason: "Debuggers need this. Other programs use it to find out whether someone is watching them, and malware to put code into other programs.",
        groups: &[&["ptrace", "process_vm_readv", "process_vm_writev"]],
    },
    Rule {
        level: Level::Look,
        title: "Can run a program that is only in memory",
        reason: "It can make a file that never reaches the disk and start it. Malware hides the next part of itself this way.",
        groups: &[
            &["memfd_create"],
            &["fexecve", "execveat", "execve", "execv", "execvp"],
        ],
    },
    Rule {
        level: Level::Look,
        title: "Can add parts to the system itself",
        reason: "Parts of the system (kernel modules) can do everything and can hide files and programs. Only few tools need this.",
        groups: &[&["init_module", "finit_module"]],
    },
    Rule {
        level: Level::Look,
        title: "Can take more rights",
        reason: "Changing its own rights lets a program do what the user normally cannot.",
        groups: &[&["setuid", "seteuid", "setreuid", "setresuid", "capset"]],
    },
    Rule {
        level: Level::Note,
        title: "Goes on in the background",
        reason: "It can leave the window where it was started and go on without it. Services do this, and also programs that want to stay unnoticed.",
        groups: &[&["daemon", "setsid"]],
    },
    Rule {
        level: Level::Note,
        title: "Uses the network",
        reason: "It can send and receive data. Look in the texts for addresses.",
        groups: &[&[
            "connect",
            "bind",
            "getaddrinfo",
            "gethostbyname",
            "SSL_connect",
            "curl_easy_perform",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Encrypts or decrypts",
        reason: "Normal for safe connections. Together with going through all files it can mean ransomware.",
        groups: &[&[
            "EVP_EncryptInit_ex",
            "EVP_DecryptInit_ex",
            "EVP_CipherInit_ex",
            "AES_set_encrypt_key",
            "RSA_public_encrypt",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Can start other programs",
        reason: "Look in the texts for the commands that it runs.",
        groups: &[&[
            "execve",
            "execv",
            "execvp",
            "execl",
            "execlp",
            "system",
            "popen",
            "posix_spawn",
            "posix_spawnp",
        ]],
    },
    Rule {
        level: Level::Note,
        title: "Looks for functions while it runs",
        reason: "The import list may not show everything that it uses.",
        groups: &[&["dlsym", "dlvsym"]],
    },
];

/// Above this, bytes look like chance: they are packed or encrypted.
const RANDOM: f64 = 7.2;
const SMALLEST_FOR_RANDOM: usize = 4096;

/// A packed program asks for these, and for little else: it looks for the others while it runs.
const UNPACKER: &[&[&str]] = &[
    &["GetProcAddress", "LdrGetProcedureAddress"],
    &["LoadLibrary", "LoadLibraryEx", "LdrLoadDll"],
    &["VirtualProtect", "VirtualAlloc"],
];
const FEW_FUNCTIONS: usize = 25;

/// All signs, the most important first.
pub fn find_signs(program: &Program) -> Vec<Sign> {
    let mut names = HashSet::new();
    for library in &program.imports {
        for function in &library.functions {
            if let Function::Name(name) = function {
                names.insert(name.as_str());
            }
        }
    }

    let rules = match program.header.format {
        Format::Windows => RULES,
        Format::Linux => LINUX_RULES,
    };
    let mut signs: Vec<Sign> = rules
        .iter()
        .filter_map(|rule| {
            let groups = rule.groups.iter();
            let found: Vec<_> = groups.map(|group| find_functions(&names, group)).collect();
            found.iter().all(|group| !group.is_empty()).then(|| Sign {
                level: rule.level,
                title: rule.title,
                reason: rule.reason,
                found: found.concat(),
            })
        })
        .collect();
    // The name of a packer explains the signs of its sections, so it comes first.
    signs.extend(packer_signs(program, &names));
    signs.extend(section_signs(program));
    if belongs_to_file(&program.bytes, &program.header) == Some(false) {
        let signer = program.signature.as_ref().and_then(|s| s.signer.clone());
        signs.push(Sign {
            level: Level::Warning,
            title: "The signature does not fit the file",
            reason: "The file was changed after it was signed, or the signature was copied from another file. Do not trust the name of the signer.",
            found: signer.into_iter().collect(),
        });
    }
    signs.sort_by_key(|sign| std::cmp::Reverse(sign.level));
    signs
}

fn find_functions(names: &HashSet<&str>, wanted: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for name in wanted {
        for name in [name.to_string(), format!("{name}A"), format!("{name}W")] {
            if names.contains(name.as_str()) {
                found.push(name);
            }
        }
    }
    found
}

/// What speaks for a packed program, apart from the sections that `section_signs` looks at.
fn packer_signs(program: &Program, names: &HashSet<&str>) -> Vec<Sign> {
    let mut signs = Vec::new();
    let packers = find_packers(program);
    if !packers.is_empty() {
        signs.push(Sign {
            level: Level::Warning,
            title: "Packed with a known tool",
            reason: "The real code is compressed or encrypted and only appears in memory while the program runs. What is shown here mostly unpacks the rest. Honest programs do this too, to be smaller or to protect themselves.",
            found: packers,
        });
    }

    let functions = program
        .imports
        .iter()
        .map(|l| l.functions.len())
        .sum::<usize>();
    let groups = UNPACKER.iter().map(|group| find_functions(names, group));
    let found: Vec<_> = groups.collect();
    if functions <= FEW_FUNCTIONS
        && found.iter().all(|group| !group.is_empty())
        && program.header.dotnet.is_none()
    {
        signs.push(Sign {
            level: Level::Look,
            title: "Asks for almost no functions",
            reason: "It asks for little more than what is needed to find other functions while it runs. Packed programs look like this, and also programs that hide what they can do.",
            found: found.concat(),
        });
    }

    if let Some(data) = find_extra_data(program) {
        let mut found = vec![format!(
            "{:#x}-{:#x}",
            data.position,
            data.position + data.size
        )];
        found.extend(data.content.map(str::to_string));
        signs.push(Sign {
            level: Level::Note,
            title: "Has more data behind the program",
            reason: "The system does not load it: the program reads it from its own file. Installers keep their files there. Shown is where it is in the file, and what it seems to be.",
            found,
        });
    }
    signs
}

fn section_signs(program: &Program) -> Vec<Sign> {
    let mut signs = Vec::new();
    let mut add = |level, title, reason, found: Vec<String>| {
        if !found.is_empty() {
            signs.push(Sign {
                level,
                title,
                reason,
                found,
            });
        }
    };
    let names = |wanted: &dyn Fn(&Section) -> bool| {
        let sections = program.sections.iter().filter(|section| wanted(section));
        sections.map(|section| section.name.clone()).collect()
    };

    // Drivers start in a part that may be changed, and Windows drops it afterwards.
    let is_driver = program.imports.iter().any(|library| {
        let name = &library.name;
        name.eq_ignore_ascii_case("ntoskrnl.exe") || name.eq_ignore_ascii_case("hal.dll")
    });
    add(
        Level::Warning,
        "Can change its own code",
        "A part of the file may be both written and run. Packed programs unpack themselves there.",
        names(&|section| {
            section.can_write()
                && section.can_run()
                && !(is_driver && section.can_be_dropped())
                && !is_for_debug_builds(section, program.header.start_address)
        }),
    );
    add(
        Level::Warning,
        "The code is missing in the file",
        "There is an empty place for code that is only filled while the program runs. Packed programs put their real code there.",
        names(&|section| {
            is_filled_later(section) && !is_for_debug_builds(section, program.header.start_address)
        }),
    );
    // Sections may share their bytes; reading them again and again would take too long.
    let mut left = program.bytes.len();
    let random = program
        .sections
        .iter()
        .filter(|section| {
            let bytes = section.bytes(&program.bytes);
            let can_read = bytes.len() <= left;
            left -= if can_read { bytes.len() } else { 0 };
            can_read
                && section.can_run()
                // .NET keeps pictures and other files in the same part as the code.
                && program.header.dotnet.is_none()
                && bytes.len() >= SMALLEST_FOR_RANDOM
                && randomness(bytes) > RANDOM
        })
        .map(|section| section.name.clone())
        .collect();
    add(
        Level::Warning,
        "The code looks packed or encrypted",
        "Its bytes look like chance. What is shown here may be only the part that unpacks the rest.",
        random,
    );

    let start = program.header.start_address;
    // Some old linkers write no size for the memory.
    let size = |section: &Section| match section.memory_size {
        0 => section.file_size,
        size => size,
    };
    let start_section = program
        .sections
        .iter()
        .find(|section| start >= section.address && start - section.address < size(section));
    if start != 0 && start_section.is_none() {
        add(
            Level::Warning,
            "Starts outside of its parts",
            "Compilers do not do this. The file was probably changed later.",
            vec![format!("{start:#x}")],
        );
    }
    if let Some(section) = start_section.filter(|_| start != 0)
        && !section.can_run()
    {
        add(
            Level::Warning,
            "Starts in a part that is no code",
            "Compilers do not do this. The file was probably changed later.",
            vec![section.name.clone()],
        );
    }
    if program.header.dotnet.is_some() {
        add(
            Level::Note,
            "Made for .NET",
            "The real code is in another form that is not shown here. Use a tool for .NET, such as ILSpy.",
            vec!["CLR header".to_string()],
        );
    }
    signs
}

/// Microsoft's linker leaves this empty place in test versions, to exchange functions while the
/// program runs. Nothing starts there.
fn is_for_debug_builds(section: &Section, start: u32) -> bool {
    let starts_here = start >= section.address && start - section.address < section.memory_size;
    section.name == ".textbss" && section.file_size == 0 && !starts_here
}

/// How much the bytes look like chance, from 0 (all the same) to 8. This is Shannon's entropy.
pub fn randomness(bytes: &[u8]) -> f64 {
    let mut counts = [0_u64; 256];
    for &byte in bytes {
        counts[byte as usize] += 1;
    }
    let total = bytes.len() as f64;
    let used = counts.iter().filter(|&&count| count > 0);
    used.map(|&count| {
        let share = count as f64 / total;
        -share * share.log2()
    })
    .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::Kind;
    use crate::pe::Library;
    use crate::pe::testing::small_file;

    fn signs(names: &[&str]) -> Vec<Sign> {
        let mut program = Program::read(small_file(Kind::Bits64)).unwrap();
        program.header.start_address = 0;
        program.imports = vec![Library {
            name: "test.dll".to_string(),
            functions: names
                .iter()
                .map(|n| Function::Name(n.to_string()))
                .collect(),
            slots: vec![0; names.len()],
            is_delayed: false,
        }];
        find_signs(&program)
    }

    #[test]
    fn needs_a_function_of_each_group() {
        let signs = signs(&["CreateProcessW", "WriteProcessMemory", "CreateRemoteThread"]);
        assert_eq!(signs.len(), 3);
        assert_eq!(signs[0].level, Level::Warning);
        assert_eq!(signs[0].found, ["WriteProcessMemory", "CreateRemoteThread"]);
        assert_eq!(signs[1].level, Level::Look);
        assert_eq!(signs[2].found, ["CreateProcessW"]);
    }

    #[test]
    fn programs_for_linux_have_signs_of_their_own() {
        let mut program = Program::read(small_file(Kind::Bits64)).unwrap();
        program.header.start_address = 0;
        program.header.format = Format::Linux;
        let Some(Function::Name(name)) = program.imports[0].functions.first_mut() else {
            panic!("the first one has a name");
        };
        *name = "ptrace".to_string();
        let signs = find_signs(&program);
        assert_eq!(signs.len(), 1);
        assert_eq!(signs[0].found, ["ptrace"]);
    }

    /// Many honest programs share memory with themselves, or write without starting anything.
    #[test]
    fn two_functions_for_the_same_step_are_no_warning() {
        assert!(signs(&["NtMapViewOfSection", "NtUnmapViewOfSection"]).is_empty());
        let signs = signs(&[
            "WriteProcessMemory",
            "NtWriteVirtualMemory",
            "VirtualAllocEx",
        ]);
        assert_eq!(signs.len(), 1);
        assert_eq!(signs[0].level, Level::Look);
    }

    #[test]
    fn a_start_outside_of_the_code_is_a_sign() {
        let program = Program::read(small_file(Kind::Bits64)).unwrap();
        let mut program = program;
        program.header.start_address = 0x1010;
        assert_eq!(find_signs(&program)[0].found, [".rdata"]);
    }

    /// Flags: 0x2000_0000 may run, 0x8000_0000 may be changed, 0x0200_0000 may be dropped.
    fn with_section(name: &str, flags: u32) -> Program {
        let mut program = Program::read(small_file(Kind::Bits64)).unwrap();
        program.header.start_address = 0;
        program.sections[0].name = name.to_string();
        program.sections[0].flags = flags;
        program
    }

    fn titles(program: &Program) -> Vec<&'static str> {
        find_signs(program).iter().map(|sign| sign.title).collect()
    }

    #[test]
    fn the_start_of_a_driver_is_no_warning() {
        let mut program = with_section("INIT", 0xA200_0000);
        assert_eq!(titles(&program), ["Can change its own code"]);
        program.imports[0].name = "ntoskrnl.exe".to_string();
        assert!(titles(&program).is_empty());
        program.sections[0].flags = 0xA000_0000;
        assert_eq!(titles(&program), ["Can change its own code"]);
    }

    #[test]
    fn the_empty_place_of_test_versions_is_no_warning() {
        let mut program = with_section(".textbss", 0xA000_0000);
        assert_eq!(titles(&program), ["Can change its own code"]);
        program.sections[0].file_size = 0;
        assert!(titles(&program).is_empty());
        program.header.start_address = 0x1010;
        let both = ["Can change its own code", "The code is missing in the file"];
        assert_eq!(titles(&program), both);
    }

    /// Built like the files of UPX: an empty place for the code, then the packed code.
    #[test]
    fn knows_a_packed_program() {
        let mut program = with_section("UPX0", 0xE000_0080);
        program.sections[0].file_size = 0;
        let names = [
            "LoadLibraryA",
            "GetProcAddress",
            "VirtualProtect",
            "ExitProcess",
        ];
        program.imports[0].functions = names
            .iter()
            .map(|n| Function::Name(n.to_string()))
            .collect();
        let signs = find_signs(&program);
        let titles: Vec<_> = signs.iter().map(|sign| sign.title).collect();
        assert_eq!(
            titles,
            [
                "Packed with a known tool",
                "Can change its own code",
                "The code is missing in the file",
                "Asks for almost no functions",
                "Looks for functions while it runs",
            ]
        );
        assert_eq!(signs[0].found, ["UPX"]);

        let more = (0..30).map(Function::Number);
        program.imports[0].functions.extend(more);
        assert!(!find_signs(&program).iter().any(|s| s.title == titles[3]));
    }

    #[test]
    fn a_start_outside_of_all_sections_is_a_sign() {
        let mut program = with_section(".text", 0x6000_0020);
        program.header.start_address = 0x1010;
        assert!(titles(&program).is_empty());
        program.header.start_address = 0x40;
        assert_eq!(titles(&program), ["Starts outside of its parts"]);
    }

    #[test]
    fn pictures_in_a_dotnet_file_are_not_packed_code() {
        let mut program = with_section(".text", 0x2000_0000);
        let position = program.bytes.len();
        // Every byte equally often.
        program
            .bytes
            .extend((0..8192_u32).map(|place| (place * 167) as u8));
        program.sections[0].file_position = position as u32;
        program.sections[0].file_size = 8192;
        assert_eq!(titles(&program), ["The code looks packed or encrypted"]);
        program.header.dotnet = program.header.imports;
        assert_eq!(titles(&program), ["Made for .NET"]);
    }

    #[test]
    fn measures_randomness() {
        assert_eq!(randomness(&[]), 0.0);
        assert_eq!(randomness(&[7; 100]), 0.0);
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(randomness(&all), 8.0);
    }
}

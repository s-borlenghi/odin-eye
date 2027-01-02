//! Opens a small invented program like the window does, and checks what the page would get.

use std::collections::BTreeMap;
use std::path::PathBuf;

use odin_eye::analysis::{Known, KnownField, KnownStructure};
use serde_json::{Value, json, to_value};

use crate::debug::{self, DebugMove};
use crate::lists::{self, List, Order};
use crate::machine::{self, Move};
use crate::session::{Session, State};
use crate::versions::{self, Kind};
use crate::views::{FunctionView, Overview};

/// A folder for one test, gone at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let name = format!("odin-eye-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn open(&self, bytes: &[u8]) -> Result<Session, String> {
        let file = self.0.join("invented");
        std::fs::write(&file, bytes).unwrap();
        Session::open(&file, &self.0.join("notes"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A 64-bit program with one section, at 0x200 in the file and 0x1000 in memory. Its start calls
/// a second function at 0x1010, which calls `WriteProcessMemory` from `test.dll`.
fn invented_program() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    let mut put = |place: usize, new: &[u8]| bytes[place..place + new.len()].copy_from_slice(new);
    put(0, b"MZ");
    put(0x3C, &[0x40]);
    put(0x40, b"PE\0\0\x64\x86\x01");
    put(0x54, &[240]);
    put(0x58, &[0x0B, 0x02]);
    put(0x68, &0x1000_u32.to_le_bytes()); // start address
    put(0x70, &0x1_4000_0000_u64.to_le_bytes());
    put(0xC4, &[16]);
    put(0xD0, &0x1080_u32.to_le_bytes()); // imports

    put(0x148, b".text");
    for (place, value) in [
        (0x150, 0x200_u32),
        (0x154, 0x1000),
        (0x158, 0x200),
        (0x15C, 0x200),
        (0x16C, 0x6000_0020),
    ] {
        put(place, &value.to_le_bytes());
    }

    put(0x200, &[0xE8, 0x0B, 0, 0, 0, 0xC3]); // call 1010; ret
    put(0x206, &[0xCC; 10]);
    put(0x210, &[0xFF, 0x15, 0xBA, 0, 0, 0, 0xC3]); // call [10D0]; ret

    put(0x280, &0x10C0_u32.to_le_bytes());
    put(0x28C, &0x1100_u32.to_le_bytes());
    put(0x290, &0x10D0_u32.to_le_bytes());
    put(0x2C0, &0x1110_u64.to_le_bytes());
    put(0x2D0, &0x1110_u64.to_le_bytes());
    put(0x300, b"test.dll");
    put(0x312, b"WriteProcessMemory");
    bytes
}

fn rows(session: &Session, list: List, query: &str, order: Order) -> Value {
    let numbers = lists::find(session, list, query, order, false, false);
    to_value(lists::read(session, list, &numbers)).unwrap()
}

#[test]
fn the_overview_has_what_the_page_shows() {
    let session = Folder::new("overview").open(&invented_program()).unwrap();
    let overview = to_value(Overview::new(&session)).unwrap();
    for (name, value) in [
        ("name", json!("invented")),
        ("machine", json!("x64")),
        ("addressSize", json!(8)),
        ("imageBase", json!("140000000")),
        ("start", json!(0x1000)),
        ("main", json!(null)),
        ("time", json!(0)),
        ("functions", json!(2)),
        ("imports", json!(1)),
        ("libraries", json!(1)),
        ("isSigned", json!(false)),
        ("signer", json!(null)),
        ("problems", json!([])),
    ] {
        assert_eq!(overview[name], value, "{name}");
    }
    assert_eq!(overview["sections"][0]["rights"], "r-x");
    assert_eq!(overview["signs"][0]["level"], "look");
    assert_eq!(overview["signs"][0]["found"], json!(["WriteProcessMemory"]));
}

#[test]
fn a_file_that_cannot_be_read_is_explained() {
    let folder = Folder::new("unreadable");
    let open = |name: &str| match Session::open(&folder.0.join(name), &folder.0) {
        Err(reason) => reason,
        Ok(_) => panic!("{name} was opened"),
    };
    assert!(open("missing.exe").starts_with("The file is not there any more."));
    assert_eq!(open("."), "This is a folder, not a file.");
}

#[test]
fn lists_can_be_filtered_and_sorted() {
    let session = Folder::new("lists").open(&invented_program()).unwrap();

    let imports = rows(&session, List::Imports, " writeprocess ", Order::Place);
    assert_eq!(imports[0]["name"], "WriteProcessMemory");
    assert_eq!(imports[0]["detail"], "test.dll");
    assert_eq!(imports[0]["uses"], 1);
    assert_eq!(
        rows(&session, List::Imports, "nothing", Order::Place),
        json!([])
    );

    // The start is used by nobody, the other function once.
    let functions = rows(&session, List::Functions, "", Order::Uses);
    assert_eq!(functions[0]["name"], "start");
    assert_eq!(functions[1]["address"], 0x1010);
    // A number that does not exist, for example from a file that was open before.
    assert!(lists::read(&session, List::Functions, &[9]).is_empty());
}

#[test]
fn texts_that_no_code_uses_can_be_left_out() {
    let mut bytes = invented_program();
    bytes[0x205..0x20D].copy_from_slice(&[0x48, 0x8D, 0x0D, 0x54, 1, 0, 0, 0xC3]); // lea rcx,[1160]; ret
    bytes[0x360..0x36B].copy_from_slice(b"Hello there");
    let session = Folder::new("used-texts").open(&bytes).unwrap();
    let names = |is_short| {
        let numbers = lists::find(&session, List::Texts, "", Order::Place, false, is_short);
        let rows = to_value(lists::read(&session, List::Texts, &numbers)).unwrap();
        let rows = rows.as_array().unwrap().clone();
        rows.iter()
            .map(|row| row["name"].to_string())
            .collect::<Vec<_>>()
    };
    assert!(names(false).len() > 1);
    assert_eq!(names(true), ["\"Hello there\""]);
}

#[test]
fn a_function_knows_who_calls_it_and_whom_it_calls() {
    let session = Folder::new("function").open(&invented_program()).unwrap();
    let function = session.program.code.function_at(0x1012).unwrap();
    let view = to_value(FunctionView::new(&session, function)).unwrap();
    assert_eq!(view["start"], 0x1010);
    assert_eq!(view["lines"].as_array().unwrap().len(), 2);
    assert_eq!(view["callers"]["rows"][0]["name"], "start");
    assert_eq!(view["callees"]["rows"][0]["name"], "WriteProcessMemory");
}

#[test]
fn names_of_the_user_are_there_again_after_opening() {
    let folder = Folder::new("names");
    let mut session = folder.open(&invented_program()).unwrap();
    session.notes.set_name(0x1010, "writer").unwrap();

    let session = folder.open(&invented_program()).unwrap();
    assert_eq!(session.program.name_of(0x1010).as_deref(), Some("writer"));
    // Another file has its own notes.
    let mut other = invented_program();
    other[0x3FF] = 1;
    let session = folder.open(&other).unwrap();
    assert_eq!(
        session.program.name_of(0x1010).as_deref(),
        Some("sub_140001010")
    );
}

/// The function that was at 0x1010 is at 0x1020, and the start calls it twice.
fn next_version() -> Vec<u8> {
    let mut bytes = invented_program();
    // call 1020; call 1020; ret
    let start = [0xE8, 0x1B, 0, 0, 0, 0xE8, 0x16, 0, 0, 0, 0xC3];
    bytes[0x200..0x20B].copy_from_slice(&start);
    bytes[0x20B..0x220].fill(0xCC);
    // call [10D0]; ret
    bytes[0x220..0x227].copy_from_slice(&[0xFF, 0x15, 0xAA, 0, 0, 0, 0xC3]);
    bytes[0x300..0x308].copy_from_slice(b"next.dll");
    bytes
}

#[test]
fn an_older_version_shows_what_changed_and_gives_its_notes() {
    let folder = Folder::new("versions");
    let mut older = folder.open(&invented_program()).unwrap();
    // The second structure is only used in a place that is gone.
    let structure = |name: &str| KnownStructure {
        name: name.to_string(),
        fields: BTreeMap::from([(
            8,
            KnownField {
                name: "health".to_string(),
                size: 4,
                ..KnownField::default()
            },
        )]),
    };
    let held = |id: &str, number| BTreeMap::from([(id.to_string(), number)]);
    older.notes.structures = Known {
        structures: BTreeMap::from([(1, structure("Player")), (2, structure("Gone"))]),
        places: BTreeMap::from([(0x1010, held("1@start", 1)), (0x1000, held("1@1003", 2))]),
        globals: BTreeMap::new(),
    };
    older.notes.set_name(0x1010, "writer").unwrap();
    older.notes.set_comment(0x1016, "goes back").unwrap();
    older.notes.set_comment(0x1000, "first").unwrap();
    older.notes.set_comment(0x1005, "last").unwrap();
    older.notes.set_comment(0x1100, "a text").unwrap();
    older
        .notes
        .set_variable(0x1010, "0@1010", "result")
        .unwrap();
    let file = folder.0.join("older");
    std::fs::write(&file, invented_program()).unwrap();

    let mut session = folder.open(&next_version()).unwrap();
    session.notes.set_comment(0x1000, "mine").unwrap();
    assert!(versions::view(&session).is_none());
    assert!(versions::find(&session, Kind::Changed, "").is_err());
    let found = versions::open(&session, &file, &folder.0.join("notes")).unwrap();
    session.older = Some(found);

    let view = to_value(versions::view(&session).unwrap()).unwrap();
    for (name, value) in [
        ("name", json!("older")),
        ("isSame", json!(false)),
        ("same", json!(1)),
        ("changed", json!(1)),
        ("added", json!(0)),
        ("imports", json!(2)),
        ("notes", json!(10)),
    ] {
        assert_eq!(view[name], value, "{name}");
    }
    let list = |kind, query| to_value(versions::find(&session, kind, query).unwrap()).unwrap();
    let changed = list(Kind::Changed, "");
    assert_eq!(changed["rows"][0]["name"], "start");
    assert_eq!(list(Kind::Changed, "nothing")["total"], 0);
    assert_eq!(list(Kind::Imports, "next.dll")["rows"][0]["isNew"], true);

    let lines = versions::read(&session, Some(0x1000), Some(0x1000)).unwrap();
    let lines = to_value(lines).unwrap();
    let lines = lines.as_array().unwrap().iter();
    let different: Vec<_> = lines.filter(|line| line["change"] != "same").collect();
    assert!(different.iter().any(|line| line["change"] == "added"));
    let lines = versions::read(&session, Some(0x1010), Some(0x1020)).unwrap();
    let lines = to_value(lines).unwrap();
    assert!(
        lines
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line["change"] == "same")
    );

    let result = versions::take_notes(&mut session).unwrap();
    assert_eq!((result.added, result.kept, result.lost), (6, 1, 3));
    let known = &session.notes.structures;
    assert_eq!(known.structures.len(), 1);
    assert_eq!(known.places[&0x1020]["1@start"], 1);
    assert_eq!(session.program.name_of(0x1020).as_deref(), Some("writer"));
    assert_eq!(session.notes.comments[&0x1000], "mine");
    assert_eq!(session.notes.comments[&0x100A], "last");
    assert_eq!(session.notes.comments[&0x1026], "goes back");
    assert_eq!(session.notes.variables[&0x1020]["0@1020"], "result");
    // The new names make no difference between the versions.
    let lines = versions::read(&session, Some(0x1010), Some(0x1020)).unwrap();
    let lines = to_value(lines).unwrap();
    assert!(
        lines
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line["change"] == "same")
    );
}

#[test]
fn problems_are_told_and_not_hidden() {
    let folder = Folder::new("problems");
    assert!(folder.open(b"Hello").is_err());
    assert!(Session::open(&folder.0.join("missing"), &folder.0).is_err());

    let state = State::default();
    let name = |session: &Session| Ok(session.sha256.clone());
    assert_eq!(state.read(name), Err("No file is open.".to_string()));
    state.replace(folder.open(&invented_program()).unwrap());
    assert_eq!(state.read(name).unwrap().len(), 64);
}

#[test]
fn the_emulator_shows_values_and_asks_about_windows() {
    let mut session = Folder::new("machine").open(&invented_program()).unwrap();
    assert!(machine::view(&mut session).is_none());
    assert!(machine::go(&mut session, Move::Step, None).is_err());
    let wrong = vec!["abc".to_string()];
    assert!(machine::start(&mut session, 0x1000, wrong).is_err());

    let given = vec!["L\"hello\"".to_string(), String::new(), "-1".to_string()];
    let view = to_value(machine::start(&mut session, 0x1000, given).unwrap()).unwrap();
    assert_eq!(view["address"], 0x1000);
    assert_eq!(view["canGoBack"], false);
    assert_eq!(view["registers"][1]["name"], "rcx");
    assert_eq!(view["registers"][1]["note"], "\"hello\"");
    assert_eq!(view["registers"][8]["value"], "0xffffffffffffffff");
    assert_eq!(view["registers"][8]["note"], "-1");
    assert_eq!(machine::look(&session, "RCX").unwrap().len(), 1);
    assert!(machine::look(&session, "?").is_err());

    let view = to_value(machine::go(&mut session, Move::Run, None).unwrap()).unwrap();
    assert_eq!(view["stop"]["kind"], "question");
    assert_eq!(view["stop"]["name"], "WriteProcessMemory");
    assert_eq!(view["stop"]["arguments"].as_array().unwrap().len(), 5);
    assert_eq!(view["address"], 0x1010);

    assert!(machine::answer(&mut session, "\"no\"").is_err());
    let view = to_value(machine::answer(&mut session, "77").unwrap()).unwrap();
    assert_eq!(view["stop"], json!(null));
    assert_eq!(view["registers"][0]["isChanged"], true);
    let view = to_value(machine::go(&mut session, Move::Out, None).unwrap()).unwrap();
    assert_eq!(view["address"], 0x1005);
    let view = to_value(machine::go(&mut session, Move::Run, None).unwrap()).unwrap();
    assert_eq!(view["stop"]["result"]["value"], "0x4d");
    assert_eq!(view["stop"]["result"]["note"], "77");
    let view = to_value(machine::go(&mut session, Move::Back, None).unwrap()).unwrap();
    assert_eq!(view["address"], 0x1005);
    let view = to_value(machine::go(&mut session, Move::To, Some(0x1005)).unwrap()).unwrap();
    assert_eq!(view["stop"]["kind"], "end");
}

/// A 64-bit program that Windows can really start. Its code is at 0x1000, its data at 0x2000:
/// it measures the text "invented" with `lstrlenA` and ends with the result plus 1.
#[cfg(all(windows, target_arch = "x86_64"))]
fn working_program() -> Vec<u8> {
    let mut bytes = vec![0; 0x600];
    let mut put = |place: usize, new: &[u8]| bytes[place..place + new.len()].copy_from_slice(new);
    put(0, b"MZ");
    put(0x3C, &[0x40]);
    put(0x40, b"PE\0\0\x64\x86\x02");
    put(0x54, &[240, 0, 0x22]); // can run, knows long addresses
    put(0x58, &[0x0B, 0x02]);
    put(0x70, &0x1_4000_0000_u64.to_le_bytes());
    put(0x148, b".text");
    put(0x170, b".data");
    for (place, value) in [
        (0x68, 0x1000_u32), // start address
        (0x6C, 0x1000),
        (0x78, 0x1000), // distance of sections in memory and in the file
        (0x7C, 0x200),
        (0x80, 6), // version of Windows
        (0x88, 6),
        (0x90, 0x3000), // size in memory, and of the headers
        (0x94, 0x200),
        (0x9C, 0x8100_0003), // writes text; addresses are not fixed
        (0xC4, 16),
        (0xD0, 0x2040), // imports
        (0xD4, 40),
        (0x150, 0x200),
        (0x154, 0x1000),
        (0x158, 0x200),
        (0x15C, 0x200),
        (0x16C, 0x6000_0020),
        (0x178, 0x200),
        (0x17C, 0x2000),
        (0x180, 0x200),
        (0x184, 0x400),
        (0x194, 0xC000_0040),
        (0x440, 0x2080),
        (0x44C, 0x20E0),
        (0x450, 0x20A0),
    ] {
        put(place, &value.to_le_bytes());
    }
    put(
        0x200,
        &[
            0x48, 0x83, 0xEC, 0x28, // sub rsp, 28
            0x48, 0x8D, 0x0D, 0xF5, 0x0F, 0, 0, // lea rcx, [2000]
            0xFF, 0x15, 0x8F, 0x10, 0, 0, // call [20A0]
            0xE8, 0x0A, 0, 0, 0, // call 1020
            0x89, 0xC1, // mov ecx, eax
            0xFF, 0x15, 0x8A, 0x10, 0, 0, // call [20A8]
        ],
    );
    put(0x220, &[0x83, 0xC0, 1, 0xC3]); // add eax, 1; ret
    put(0x400, b"invented\0");
    for place in [0x480, 0x4A0] {
        put(place, &0x20B0_u64.to_le_bytes());
        put(place + 8, &0x20C0_u64.to_le_bytes());
    }
    put(0x4B2, b"lstrlenA");
    put(0x4C2, b"ExitProcess");
    put(0x4E0, b"KERNEL32.dll");
    bytes
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn debugs_the_open_program() {
    let folder = Folder::new("debugger");
    let mut session = folder.open(&working_program()).unwrap();
    debug::set_breakpoint(&mut session, "0x140001020", true).unwrap();
    assert!(debug::set_breakpoint(&mut session, "0x140002000", true).is_err());
    assert!(debug::set_breakpoint(&mut session, "what is this", true).is_err());

    let now = to_value(debug::start(&mut session, "one two", false, true).unwrap()).unwrap();
    assert_eq!(now["state"], json!({"kind": "paused", "why": "start"}));
    assert_eq!(now["address"], 0x1000);
    assert!(
        now["lines"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("sub rsp")
    );
    assert_eq!(now["modules"][0]["name"], "invented");

    // The addresses of the page lead to the right place, wherever Windows put the program.
    let memory = to_value(debug::look(&session, "0x140002000").unwrap()).unwrap();
    assert_eq!(memory[0]["text"], "invented........");
    assert!(debug::look(&session, "nowhere").is_err());

    // The value of a search can be held and changed.
    use crate::memory::{Question, Sort, change, hold, search};
    let found = search(&session, Sort::Text, Question::Is, "invented", true).unwrap();
    let found = to_value(found).unwrap();
    let mut rows = found["rows"].as_array().unwrap().iter();
    let row = rows.find(|row| row["address"].as_str().unwrap().ends_with("2000"));
    let row = row.unwrap();
    assert_eq!(
        (&row["now"], &row["old"]),
        (&json!("invented"), &json!("invented"))
    );
    assert!(row["name"].is_string());
    let place = row["address"].as_str().unwrap().to_string();
    let held = to_value(hold(&session, &place, true).unwrap()).unwrap();
    assert_eq!(held["held"][0]["address"], json!(place));
    let changed = to_value(change(&session, &place, "INVENTED").unwrap()).unwrap();
    assert_eq!(changed["held"][0]["now"], "INVENTED");
    assert_eq!(changed["held"][0]["old"], "INVENTED");
    assert!(change(&session, &place, "much too long").is_err());
    let again = search(&session, Sort::Text, Question::Changed, "", false).unwrap();
    assert_eq!(to_value(again).unwrap()["count"], 1);
    change(&session, &place, "invented").unwrap();
    let free = to_value(hold(&session, &place, false).unwrap()).unwrap();
    assert_eq!(free["held"], json!([]));
    assert!(search(&session, Sort::Wide, Question::Any, "", true).is_err());

    let mut go = |how, to| {
        // A slow computer may need longer than the page wants to wait.
        let mut now = to_value(debug::go(&mut session, how, to).unwrap()).unwrap();
        while now["state"]["kind"] == "running" {
            std::thread::sleep(std::time::Duration::from_millis(10));
            now = to_value(debug::view(&session).unwrap()).unwrap();
        }
        now
    };
    let now = go(DebugMove::To, Some(0x100B));
    assert_eq!(now["address"], 0x100B);
    assert_eq!(now["call"]["name"], "lstrlenA");
    let rcx = &now["registers"][1];
    assert_eq!(
        (&rcx["name"], &rcx["note"]),
        (&json!("rcx"), &json!("\"invented\""))
    );
    assert_eq!(go(DebugMove::Over, None)["registers"][0]["value"], "8");
    let now = go(DebugMove::Run, None);
    assert_eq!(now["state"]["why"], "breakpoint");
    assert_eq!(now["address"], 0x1020);
    assert_eq!(now["frames"][1]["address"], 0x1016);

    // A condition that is not true, and a place that is read by the function of the system.
    assert!(debug::set_condition(&mut session, "0x140001020", "rax is 5").is_err());
    let points = debug::set_condition(&mut session, "0x140001020", "u8[0x140002000] == 0x69");
    let points = to_value(points.unwrap()).unwrap();
    assert_eq!(points[0]["condition"], "u8[0x140002000] == 0x69");
    let on = |place, is_on| debug::watch(&session, place, None, true, is_on);
    let now = to_value(on("0x140002000", true).unwrap()).unwrap();
    assert_eq!(now["watched"][0]["size"], 4);
    assert!(on("0x10", true).is_err());
    let now = to_value(on("0x140002000", false).unwrap()).unwrap();
    assert_eq!(now["watched"], json!([]));

    debug::set_register(&mut session, "rax", "0x40").unwrap();
    assert!(debug::set_register(&mut session, "rax", "many").is_err());
    debug::set_breakpoint(&mut session, "ExitProcess", true).unwrap();
    assert!(debug::set_breakpoint(&mut session, "NoSuchFunction", true).is_err());
    let now = to_value(debug::go(&mut session, DebugMove::Run, None).unwrap()).unwrap();
    assert_eq!(now["state"]["why"], "breakpoint");
    assert_eq!(now["address"], Value::Null);
    assert_eq!(now["place"], "ExitProcess");
    assert_eq!(now["call"]["arguments"][0]["value"], "0x41");
    let now = to_value(debug::go(&mut session, DebugMove::Run, None).unwrap()).unwrap();
    assert_eq!(now["state"], json!({"kind": "ended", "code": "0x41"}));
    assert!(debug::look(&session, "0x140002000").unwrap().is_empty());
    assert!(crate::memory::view(&session).is_err());
}

/// The same as a 32-bit program. Windows runs it in another way.
#[cfg(all(windows, target_arch = "x86_64"))]
fn working_32_bit_program() -> Vec<u8> {
    let mut bytes = vec![0; 0x600];
    let mut put = |place: usize, new: &[u8]| bytes[place..place + new.len()].copy_from_slice(new);
    put(0, b"MZ");
    put(0x3C, &[0x40]);
    put(0x40, b"PE\0\0\x4C\x01\x02");
    put(0x54, &[224, 0, 0x02, 0x01]);
    put(0x58, &[0x0B, 0x01]);
    put(0x138, b".text");
    put(0x160, b".data");
    for (place, value) in [
        (0x68, 0x1000_u32),
        (0x74, 0x40_0000),
        (0x78, 0x1000),
        (0x7C, 0x200),
        (0x80, 6),
        (0x88, 6),
        (0x90, 0x3000),
        (0x94, 0x200),
        (0x9C, 0x8100_0003),
        (0xB4, 16),
        (0xC0, 0x2040),
        (0xC4, 40),
        (0x140, 0x200),
        (0x144, 0x1000),
        (0x148, 0x200),
        (0x14C, 0x200),
        (0x15C, 0x6000_0020),
        (0x168, 0x200),
        (0x16C, 0x2000),
        (0x170, 0x200),
        (0x174, 0x400),
        (0x184, 0xC000_0040),
        (0x440, 0x2080),
        (0x44C, 0x20E0),
        (0x450, 0x20A0),
        (0x480, 0x20B0),
        (0x484, 0x20C0),
        (0x4A0, 0x20B0),
        (0x4A4, 0x20C0),
    ] {
        put(place, &value.to_le_bytes());
    }
    put(
        0x200,
        &[
            0x68, 0, 0x20, 0x40, 0, // push 402000
            0xFF, 0x15, 0xA0, 0x20, 0x40, 0, // call [4020A0]
            0xE8, 0x10, 0, 0, 0,    // call 401020
            0x50, // push eax
            0xFF, 0x15, 0xA4, 0x20, 0x40, 0, // call [4020A4]
        ],
    );
    put(0x220, &[0x83, 0xC0, 1, 0xC3]); // add eax, 1; ret
    put(0x400, b"invented\0");
    put(0x4B2, b"lstrlenA");
    put(0x4C2, b"ExitProcess");
    put(0x4E0, b"KERNEL32.dll");
    bytes
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn debugs_a_32_bit_program() {
    for is_hidden in [false, true] {
        let folder = Folder::new(&format!("debugger-32-{is_hidden}"));
        let mut session = folder.open(&working_32_bit_program()).unwrap();
        debug::set_breakpoint(&mut session, "0x401020", true).unwrap();
        debug::start(&mut session, "", is_hidden, true).unwrap();
        // The function of the system reads the text.
        debug::watch(&session, "0x402000", Some(8), true, true).unwrap();
        use crate::memory::{Question, Sort, search};
        let found = search(&session, Sort::Text, Question::Is, "invented", true).unwrap();
        assert!(to_value(found).unwrap()["count"].as_u64().unwrap() >= 1);
        let mut go = |how, to| {
            let mut now = to_value(debug::go(&mut session, how, to).unwrap()).unwrap();
            while now["state"]["kind"] == "running" {
                std::thread::sleep(std::time::Duration::from_millis(10));
                now = to_value(debug::view(&session).unwrap()).unwrap();
            }
            now
        };
        let now = go(DebugMove::Step, None);
        assert_eq!(now["state"]["why"], "step");
        assert_eq!(now["address"], 0x1005);
        assert_eq!(now["call"]["name"], "lstrlenA");
        assert_eq!(now["stack"][0]["note"], "\"invented\"");
        assert_eq!(now["registers"].as_array().unwrap()[0]["name"], "eax");
        let now = go(DebugMove::Run, None);
        assert_eq!(now["state"]["kind"], "watched");
        assert_eq!(now["state"]["old"], now["state"]["new"]);
        assert_eq!(now["watched"][0]["size"], 8);
        assert_eq!(now["address"], Value::Null);
        // It reads the letters one after the other.
        let mut now = go(DebugMove::To, Some(0x100B));
        while now["state"]["kind"] == "watched" {
            now = go(DebugMove::To, Some(0x100B));
        }
        assert_eq!(now["registers"][0]["value"], "8");
        let now = go(DebugMove::Run, None);
        assert_eq!(now["address"], 0x1020);
        assert_eq!(now["frames"][1]["address"], 0x1010);
        let now = go(DebugMove::Out, None);
        assert_eq!(now["address"], 0x1010);
        assert_eq!(now["registers"][0]["value"], "9");
        let now = go(DebugMove::Run, None);
        assert_eq!(now["state"], json!({"kind": "ended", "code": "9"}));
    }
}

/// Ends its program, also if the test fails: otherwise it would run for ever.
#[cfg(all(windows, target_arch = "x86_64"))]
struct Alone(std::process::Child);

#[cfg(all(windows, target_arch = "x86_64"))]
impl Drop for Alone {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn joins_a_running_copy_of_the_open_file() {
    let folder = Folder::new("join");
    let mut bytes = working_program();
    // sub rsp, 28; then always the same: lea rcx, [2000]; call lstrlenA; jmp back
    bytes[0x211..0x213].copy_from_slice(&[0xEB, 0xF1]);
    let mut session = folder.open(&bytes).unwrap();
    assert!(debug::copies(&session).is_empty());
    let mut command = std::process::Command::new(&session.path);
    let mut alone = Alone(command.stdout(std::process::Stdio::null()).spawn().unwrap());
    let copies = to_value(debug::copies(&session)).unwrap();
    assert_eq!(copies[0]["id"], alone.0.id());
    assert!(debug::join(&mut session, std::process::id(), false).is_err());

    let now = to_value(debug::join(&mut session, alone.0.id(), false).unwrap()).unwrap();
    assert_eq!(now["state"], json!({"kind": "paused", "why": "joined"}));
    assert_eq!(now["isJoined"], true);
    debug::set_breakpoint(&mut session, "0x14000100b", true).unwrap();
    let mut now = to_value(debug::go(&mut session, DebugMove::Run, None).unwrap()).unwrap();
    while now["state"]["kind"] == "running" {
        std::thread::sleep(std::time::Duration::from_millis(5));
        now = to_value(debug::view(&session).unwrap()).unwrap();
    }
    assert_eq!(now["address"], 0x100B);
    assert_eq!(now["call"]["name"], "lstrlenA");
    let now = to_value(debug::leave(&mut session).unwrap()).unwrap();
    assert_eq!(now["state"]["kind"], "left");
    assert!(crate::memory::view(&session).is_err());
    // It still runs, and can be joined again.
    assert!(alone.0.try_wait().unwrap().is_none());
    debug::join(&mut session, alone.0.id(), true).unwrap();
    session.debugging = None;
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(alone.0.try_wait().unwrap().is_none());
}

#[test]
fn says_which_files_cannot_be_debugged() {
    let folder = Folder::new("no-debugger");
    let mut bytes = invented_program();
    bytes[0x57] = 0x20; // a library
    let mut session = folder.open(&bytes).unwrap();
    let Err(problem) = debug::start(&mut session, "", false, true) else {
        panic!("it was started");
    };
    let expected = if cfg!(windows) {
        "A library"
    } else {
        "Programs can only"
    };
    assert!(problem.starts_with(expected), "{problem}");
    assert!(debug::view(&session).is_none());
    assert!(debug::go(&mut session, DebugMove::Run, None).is_err());
}

#[cfg(windows)]
#[test]
fn does_not_run_a_file_that_has_changed() {
    let folder = Folder::new("changed");
    let mut session = folder.open(&invented_program()).unwrap();
    std::fs::write(&session.path, b"something else").unwrap();
    let Err(problem) = debug::start(&mut session, "", false, true) else {
        panic!("it was started");
    };
    assert!(problem.starts_with("The file has changed"));
}

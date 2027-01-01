//! Opens a small invented program like the window does, and checks what the page would get.

use std::path::PathBuf;

use serde_json::{Value, json, to_value};

use crate::lists::{self, List, Order};
use crate::machine::{self, Move};
use crate::session::{Session, State};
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

//! The desktop app: connects the page to the library. The page is in `app/src`.

// No extra console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod debug;
mod folders;
mod lists;
mod machine;
mod memory;
mod notes;
mod session;
mod structures;
#[cfg(test)]
mod tests;
mod values;
mod versions;
mod views;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // A plugin starts before the window, which already needs its folder.
        .plugin(folders::plugin())
        .manage(session::State::default())
        .invoke_handler(tauri::generate_handler![
            commands::open_file,
            commands::open_practice,
            commands::find_rows,
            commands::read_rows,
            commands::read_function,
            commands::read_rust,
            commands::read_references,
            commands::read_bytes,
            commands::go_to,
            commands::search,
            commands::set_name,
            commands::set_comment,
            commands::set_variable,
            commands::take_out,
            commands::export_notes,
            commands::import_notes,
            commands::open_older,
            commands::read_comparison,
            commands::find_differences,
            commands::read_difference,
            commands::take_notes,
            commands::start_machine,
            commands::read_machine,
            commands::move_machine,
            commands::answer_machine,
            commands::look_machine,
            commands::start_debugger,
            commands::read_debugger,
            commands::move_debugger,
            commands::pause_debugger,
            commands::stop_debugger,
            commands::list_processes,
            commands::read_copies,
            commands::join_debugger,
            commands::leave_debugger,
            commands::set_breakpoint,
            commands::read_breakpoints,
            commands::show_thread,
            commands::set_register,
            commands::look_debugger,
            commands::write_debugger,
            commands::search_memory,
            commands::read_matches,
            commands::change_memory,
            commands::hold_memory,
            commands::watch_memory,
            commands::set_condition,
            commands::open_site,
        ])
        .build(tauri::generate_context!())
        .expect("the window could not be opened")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<session::State>().close();
            }
        });
}

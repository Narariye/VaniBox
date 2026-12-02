// Mencegah jendela console tambahan di Windows pada build release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    project_soundboard_lib::run()
}

//! mangadl-tauri — окно приложения: основной UI загрузчика + QA-панель
//! тестирования источников (фича `devtools`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mangadl_tauri_lib::run()
}

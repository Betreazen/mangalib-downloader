// Команды плагина → автоматические permissions allow-/deny-<команда>.
const COMMANDS: &[&str] = &["insets", "open_url"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}

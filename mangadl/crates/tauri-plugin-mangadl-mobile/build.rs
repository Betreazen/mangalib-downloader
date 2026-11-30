// Команды плагина → автоматические permissions allow-/deny-<команда>.
const COMMANDS: &[&str] = &[
    "insets",
    "open_url",
    "session_selftest",
    "google_sign_in_probe",
    "download_service_probe",
    "storage_status",
    "storage_request_all_files",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}

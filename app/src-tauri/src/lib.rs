use serde::Serialize;

/// A supported wheel, as sent to the frontend.
#[derive(Serialize)]
struct WheelInfo {
    id: String,
    name: &'static str,
    max_range: u16,
}

#[tauri::command]
fn supported_wheels() -> Vec<WheelInfo> {
    oversteer_core::WHEELS
        .iter()
        .map(|w| WheelInfo {
            id: w.id.to_string(),
            name: w.name,
            max_range: w.max_range,
        })
        .collect()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![supported_wheels])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

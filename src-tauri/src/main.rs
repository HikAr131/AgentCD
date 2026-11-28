#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = agentcd_lib::app::cleanup::run_if_requested(&args) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    if let Some(code) = agentcd_lib::app::webview_setup::run_if_requested(&args) {
        std::process::exit(code);
    }
    agentcd_lib::run();
}

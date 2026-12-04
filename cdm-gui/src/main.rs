mod config;
mod config_schema;
mod daemon;
mod ipc;
mod logging;
mod model;
mod platform;
mod theme;
mod ui;

fn main() {
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" | "version" => {
                print_version();
                return;
            }
            // Used by the `cdm` launcher to reject a stale client before it
            // opens a window. Keep this cheap: it must not initialize logging
            // or the UI.
            "--ipc-version" => {
                println!("{}", ipc::PROTOCOL_VERSION);
                return;
            }
            _ => {}
        }
    }
    logging::init();
    ui::run();
}

fn print_version() {
    println!(
        "cdm-gui {} ({}, {}, {})",
        env!("CDM_VERSION"),
        env!("CDM_BUILD_COMMIT"),
        env!("CDM_BUILD_DATE"),
        env!("CDM_CHANNEL")
    );
}

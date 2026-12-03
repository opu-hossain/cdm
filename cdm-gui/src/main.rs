mod config;
mod config_schema;
mod daemon;
mod ipc;
mod logging;
mod model;
mod text_edit;
mod theme;
mod ui;

fn main() {
    if let Some(arg) = std::env::args().nth(1)
        && matches!(arg.as_str(), "--version" | "-V" | "version")
    {
        print_version();
        return;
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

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
    logging::init();
    ui::run();
}

mod app;
mod cli;
mod config;
mod downloads;
mod log;
mod md;
#[allow(dead_code)]
mod ops;
mod state;
mod storage;
mod ui;
mod uploads;

fn main() {
    app::run();
}

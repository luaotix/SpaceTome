#![windows_subsystem = "windows"]
mod activation;
mod clip;
mod commands;
mod focus;
mod recorder;
mod service;
mod shortcuts;
mod space_input;

mod editor;
mod frame;
mod hooks;
mod host;
mod native;
mod popup;
mod view;

fn main() -> std::process::ExitCode {
    match host::run() {
        Ok(status) => status,
        Err(reason) => {
            native::notify(0, &reason);
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod window_tests;

space_core::mark_edition!();

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;

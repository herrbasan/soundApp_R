//! SoundApp R's setup program: install, update and uninstall.
//!
//! Everything it does lives in `nui_shell::setup`; this crate only declares
//! what SoundApp R is (`spec`) and starts the flow.

#![windows_subsystem = "windows"]

fn main() {
    nui_shell::setup::run(&soundapp_setup::spec::SPEC);
}

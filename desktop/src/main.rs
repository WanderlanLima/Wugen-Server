//! Wugen Server for Windows and Linux: hosts a rugen-server for friends, with
//! or without a tunnel. The Android app does the same on a phone.

// no console window behind the program
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod data;
mod host;
#[cfg(test)]
mod live;
mod net;
mod rules;
mod settings;
mod strike;
mod text;
mod ui;

use eframe::egui;
use std::path::PathBuf;

/// Where the settings and the server's data live: `WUGEN_SERVER_HOME`, else
/// the usual place of the system.
fn home() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("WUGEN_SERVER_HOME") {
        return Some(dir);
    }
    if cfg!(windows) {
        return Some(var("LOCALAPPDATA")?.join("Wugen Server"));
    }
    let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?;
    Some(data.join("wugen-server"))
}

/// Windows: whatever ends this program ends the ones it started too.
#[cfg(windows)]
fn end_together() {
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain calls on a job of our own; its handle stays open on
    // purpose, the system closes it when this program ends
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        );
        AssignProcessToJobObject(job, GetCurrentProcess());
    }
}

fn fail(text: &str) {
    eprintln!("{text}");
    rfd::MessageDialog::new()
        .set_title("Wugen Server")
        .set_level(rfd::MessageLevel::Error)
        .set_description(text)
        .show();
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("Wugen Server {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    #[cfg(windows)]
    end_together();
    let Some(home) = home() else {
        return fail("Não encontrei a pasta do usuário.");
    };
    if let Err(e) = std::fs::create_dir_all(&home) {
        return fail(&format!("Não consegui criar {}: {e}", home.display()));
    }
    // two windows on the same data would break it; freed when the program ends
    let lock = std::fs::File::create(home.join("lock"));
    match lock.as_ref().map(std::fs::File::try_lock) {
        Ok(Err(std::fs::TryLockError::WouldBlock)) => return fail("O Wugen Server já está aberto."),
        Ok(Ok(())) => {}
        other => eprintln!("lock: {other:?}"),
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wugen Server")
            .with_app_id("wugen-server")
            .with_inner_size([1040.0, 760.0])
            .with_min_inner_size([820.0, 480.0])
            .with_icon(strike::icon(64)),
        ..Default::default()
    };
    let run = eframe::run_native("Wugen Server", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc, &home)))));
    if let Err(e) = run {
        fail(&format!("Não consegui abrir a janela: {e}"));
    }
}

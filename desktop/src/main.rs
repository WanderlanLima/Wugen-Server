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
mod update;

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

/// Windows: whatever ends this program ends the ones it started too, but for
/// the new version it opens last (`together` off).
#[cfg(windows)]
fn end_together(together: bool) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: plain calls on a job of our own; its handle stays open on
    // purpose, the system closes it when this program ends
    unsafe {
        let job = *JOB.get_or_init(|| CreateJobObjectW(std::ptr::null(), std::ptr::null()) as usize) as HANDLE;
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        if together {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        );
        if together {
            AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}

/// Opened to start the server at once (it ran before an update).
const HOST: &str = "--host";

fn fail(text: &str) {
    eprintln!("{text}");
    rfd::MessageDialog::new()
        .set_title("Wugen Server")
        .set_level(rfd::MessageLevel::Error)
        .set_description(text)
        .show();
}

/// `--update`: a newer version goes in without a window. What it replaced
/// goes once this program ended (`--tidy`).
fn update_only(lock: std::io::Result<std::fs::File>) -> i32 {
    match update::Updater::once() {
        Ok(None) => println!("Wugen Server {}: é a versão mais nova.", env!("CARGO_PKG_VERSION")),
        Ok(Some(exe)) => {
            println!("Wugen Server atualizado.");
            drop(lock);
            #[cfg(windows)]
            end_together(false);
            let _ = std::process::Command::new(exe).arg("--tidy").env_remove("WUGEN_SERVER_VERSION").spawn();
        }
        Err(e) => {
            eprintln!("Wugen Server: {e}");
            return 1;
        }
    }
    0
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("Wugen Server {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if std::env::args().any(|a| a == "--tidy") {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(std::path::Path::parent) {
            update::tidy(dir);
        }
        return;
    }
    #[cfg(windows)]
    end_together(true);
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
    if std::env::args().any(|a| a == "--update") {
        std::process::exit(update_only(lock));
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
    let next = ui::Next::default();
    let told = next.clone();
    let host = std::env::args().any(|a| a == HOST);
    let run = eframe::run_native(
        "Wugen Server",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, &home, told, host)))),
    );
    if let Err(e) = run {
        fail(&format!("Não consegui abrir a janela: {e}"));
    }
    // a new version took this one's place
    let next = next.lock().ok().and_then(|mut n| n.take());
    if let Some((exe, host)) = next {
        drop(lock);
        #[cfg(windows)]
        end_together(false);
        let mut open = std::process::Command::new(exe);
        if host {
            open.arg(HOST);
        }
        if let Err(e) = open.spawn() {
            fail(&format!("O Wugen Server foi atualizado, mas não consegui abrir de novo: {e}"));
        }
    }
}

use std::process::{Child, Command};
use std::sync::Mutex;
use tauri::path::BaseDirectory;
use tauri::{Manager, RunEvent};

mod audiofix;
mod modules;
mod sfw;
mod torrent;

use std::sync::Arc;
use torrent::Torrents;

#[tauri::command]
async fn torrent_start(
    t: tauri::State<'_, Arc<Torrents>>,
    info_hash: String,
    file_idx: Option<usize>,
    trackers: Vec<String>,
) -> Result<torrent::Started, String> {
    t.start(&info_hash, file_idx, &trackers).await
}

#[tauri::command]
async fn torrent_stop(t: tauri::State<'_, Arc<Torrents>>, id: Option<u64>) -> Result<(), String> {
    t.stop(id).await;
    Ok(())
}

#[tauri::command]
async fn module_installed(app: tauri::AppHandle, id: String) -> Result<bool, String> {
    modules::installed(&modules::root(&app)?, &id)
}

#[tauri::command]
async fn module_install(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let root = modules::root(&app)?;
    tauri::async_runtime::spawn_blocking(move || modules::install(&root, &id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn module_uninstall(app: tauri::AppHandle, id: String) -> Result<(), String> {
    modules::uninstall(&modules::root(&app)?, &id)
}

/// Raw bytes, not JSON, so a model reaches the page without being re-encoded.
#[tauri::command]
async fn module_file(app: tauri::AppHandle, id: String, name: String) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(modules::file(&modules::root(&app)?, &id, &name)?))
}

/// Where the player sends streams with undecodable audio; errors if the ffmpeg module is missing.
#[tauri::command]
async fn audio_fix_base(f: tauri::State<'_, Arc<audiofix::AudioFix>>) -> Result<String, String> {
    let f = f.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f.base()).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn audio_probe(f: tauri::State<'_, Arc<audiofix::AudioFix>>, src: String) -> Result<audiofix::Probe, String> {
    let f = f.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f.probe(&src)).await.map_err(|e| e.to_string())?
}

/// Where the running conversion really starts, in seconds (None until its first fragment is out).
#[tauri::command]
fn audio_fix_start(f: tauri::State<'_, Arc<audiofix::AudioFix>>) -> Option<f64> {
    f.first()
}

#[tauri::command]
fn audio_fix_stop(f: tauri::State<'_, Arc<audiofix::AudioFix>>) {
    f.stop();
}

#[tauri::command]
fn torrent_status(t: tauri::State<'_, Arc<Torrents>>, id: u64) -> Option<torrent::Status> {
    t.status(id)
}

struct Server(Mutex<Option<Child>>);

/// Starts the bundled Suwayomi server with Java from PATH, bound to localhost only.
// Limit: needs Java 21 on PATH; bundle a JRE (jlink) when shipping to other machines.
fn spawn_server(app: &tauri::AppHandle) -> Result<Child, Box<dyn std::error::Error>> {
    // Java can't load a jar from a \\?\ (verbatim) path, which is what Tauri resolves on Windows.
    let plain = |p: std::path::PathBuf| {
        let s = p.to_string_lossy().into_owned();
        s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
    };
    let jar = plain(app.path().resolve("server/suwayomi.jar", BaseDirectory::Resource)?);
    let root = plain(app.path().app_local_data_dir()?.join("suwayomi"));
    let cfg = "-Dsuwayomi.tachidesk.config.server.";
    let mut cmd = Command::new("java");
    cmd.arg(format!("{cfg}rootDir={root}"))
        .arg(format!("{cfg}ip=127.0.0.1"))
        .arg(format!("{cfg}port=4567"))
        .arg(format!("{cfg}webUIEnabled=false"))
        .arg(format!("{cfg}initialOpenInBrowserEnabled=false"))
        .arg(format!("{cfg}systemTrayEnabled=false"))
        .arg("-jar")
        .arg(jar);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd.spawn()?)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // A server already listening on 4567 (left over, or run by hand) is fine:
            // ours then fails to bind and exits, and the UI talks to the existing one.
            let child = spawn_server(app.handle())
                .inspect_err(|e| eprintln!("could not start server: {e}"))
                .ok();
            app.manage(Server(Mutex::new(child)));
            std::thread::spawn(sfw::serve);
            // Temporary only: wiped on start, when playback ends, and on exit.
            let cache = app.path().app_cache_dir()?.join("stream-cache");
            app.manage(Torrents::new(cache));
            app.manage(audiofix::AudioFix::new(modules::root(app.handle())?));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            torrent_start,
            torrent_stop,
            torrent_status,
            module_installed,
            module_install,
            module_uninstall,
            module_file,
            audio_fix_base,
            audio_probe,
            audio_fix_start,
            audio_fix_stop
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(mut child) = app.state::<Server>().0.lock().unwrap().take() {
                    let _ = child.kill();
                }
                app.state::<Arc<audiofix::AudioFix>>().stop();
                tauri::async_runtime::block_on(app.state::<Arc<Torrents>>().shutdown());
            }
        });
}

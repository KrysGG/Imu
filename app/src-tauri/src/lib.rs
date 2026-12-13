use std::process::Child;
use std::sync::Mutex;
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

/// Starts reading a subtitle track out of the video (the ffmpeg module), from `t` seconds on.
#[tauri::command]
async fn sub_start(f: tauri::State<'_, Arc<audiofix::AudioFix>>, src: String, t: f64, track: u32) -> Result<(), String> {
    f.sub_start(&src, t, track)
}

/// The whole cues read since `from`, and the offset to ask from next time.
#[tauri::command]
fn sub_text(f: tauri::State<'_, Arc<audiofix::AudioFix>>, from: usize) -> (String, usize) {
    f.sub_text(from)
}

#[tauri::command]
fn sub_stop(f: tauri::State<'_, Arc<audiofix::AudioFix>>) {
    f.sub_stop();
}

#[tauri::command]
fn torrent_status(t: tauri::State<'_, Arc<Torrents>>, id: u64) -> Option<torrent::Status> {
    t.status(id)
}

#[tauri::command]
fn ports(p: tauri::State<'_, Ports>) -> Ports {
    *p.inner()
}

#[derive(Clone, Copy, serde::Serialize)]
struct Ports {
    manga: u16,
    sfw: u16,
}

/// Windows can reserve Imu's usual ports: Hyper-V/WSL/Docker claim port blocks at boot anywhere in
/// the dynamic range, which some PCs start at 1024. So each port has fallbacks well above that,
/// kept the same between launches (stored repo URLs carry the SFW port), then any free port.
fn candidates(p: u16) -> [u16; 4] {
    [p, p + 20000, p + 30000, 0]
}

/// A localhost HTTP server on the first candidate port that can be had.
pub(crate) fn listen(p: u16) -> Option<(tiny_http::Server, u16)> {
    candidates(p).into_iter().find_map(|c| {
        let s = tiny_http::Server::http(("127.0.0.1", c)).ok()?;
        let port = s.server_addr().to_ip()?.port();
        Some((s, port))
    })
}

/// The port for Suwayomi: one where a server already answers (left over, or run by hand), else the
/// first that is free. ponytail: a port freed here could be taken before Java binds it; rare.
fn manga_port() -> u16 {
    use std::net::{SocketAddr, TcpListener, TcpStream};
    candidates(4567)
        .into_iter()
        .find_map(|p| {
            let addr = SocketAddr::from(([127, 0, 0, 1], p));
            if p != 0 && TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).is_ok() {
                return Some(p);
            }
            TcpListener::bind(addr).ok()?.local_addr().ok().map(|a| a.port())
        })
        .unwrap_or(4567)
}

struct Server(Mutex<Option<Child>>);

/// Starts the bundled Suwayomi server with the bundled Java runtime (tools/get-server.ps1 builds it),
/// bound to localhost only. Falls back to Java on PATH when the runtime isn't there.
/// Desktop only: Android gets its own manga backend (docs/ANDROID.md, phase 3).
#[cfg(desktop)]
fn spawn_server(app: &tauri::AppHandle, port: u16) -> Result<Child, Box<dyn std::error::Error>> {
    use std::process::Command;
    use tauri::path::BaseDirectory;
    // Java can't load a jar from a \\?\ (verbatim) path, which is what Tauri resolves on Windows.
    let plain = |p: std::path::PathBuf| {
        let s = p.to_string_lossy().into_owned();
        s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
    };
    let jar = plain(app.path().resolve("server/suwayomi.jar", BaseDirectory::Resource)?);
    let root = plain(app.path().app_local_data_dir()?.join("suwayomi"));
    let cfg = "-Dsuwayomi.tachidesk.config.server.";
    // Not under server/: the GraphQL schema scanner (ClassGraph) skips jars beside or below the
    // runtime's parent folder as JDK files, and the server then fails to start.
    let bundled = app.path().resolve("runtime/jre/bin/java.exe", BaseDirectory::Resource)?;
    let java = if bundled.exists() { plain(bundled) } else { "java".into() };
    let mut cmd = Command::new(java);
    cmd.arg(format!("{cfg}rootDir={root}"))
        .arg(format!("{cfg}ip=127.0.0.1"))
        .arg(format!("{cfg}port={port}"))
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
    let child = cmd.spawn()?;
    #[cfg(windows)]
    tie_to_imu(&child);
    Ok(child)
}

/// Puts the server (and the browser it starts) in a job Windows kills when Imu exits, however it
/// exits: closed, crashed, or ended by an installer. A server left behind keeps the library
/// database locked, and every later start then fails.
#[cfg(windows)]
fn tie_to_imu(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return eprintln!("server: no job object; it may outlive Imu");
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of_val(&info) as u32;
        let set = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size);
        if set == 0 || AssignProcessToJobObject(job, child.as_raw_handle().cast()) == 0 {
            eprintln!("server: could not tie it to Imu; it may outlive Imu");
        }
        // The job handle stays open on purpose: Windows closes it when Imu exits, killing the job.
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // A server already listening on the port (left over, or run by hand) is fine:
            // ours then fails to bind and exits, and the UI talks to the existing one.
            let manga = manga_port();
            #[cfg(desktop)]
            let child = spawn_server(app.handle(), manga)
                .inspect_err(|e| eprintln!("could not start server: {e}"))
                .ok();
            #[cfg(mobile)]
            let child = None;
            app.manage(Server(Mutex::new(child)));
            let sfw = match listen(sfw::PORT) {
                Some((server, port)) => {
                    std::thread::spawn(move || sfw::serve(server));
                    port
                }
                None => {
                    eprintln!("sfw filter: no free port");
                    sfw::PORT
                }
            };
            app.manage(Ports { manga, sfw });
            // Temporary only: wiped on start, when playback ends, and on exit.
            let cache = app.path().app_cache_dir()?.join("stream-cache");
            app.manage(Torrents::new(cache));
            app.manage(audiofix::AudioFix::new(modules::root(app.handle())?));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ports,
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
            audio_fix_stop,
            sub_start,
            sub_text,
            sub_stop
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(mut child) = app.state::<Server>().0.lock().unwrap().take() {
                    let _ = child.kill();
                }
                app.state::<Arc<audiofix::AudioFix>>().stop();
                app.state::<Arc<audiofix::AudioFix>>().sub_stop();
                tauri::async_runtime::block_on(app.state::<Arc<Torrents>>().shutdown());
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn taken_port_falls_back() {
        // Whichever port the first gets (4590 itself may be reserved on this PC), the second must
        // still get one, from the same fallbacks.
        let (_first, p) = super::listen(4590).unwrap();
        let (_second, q) = super::listen(4590).unwrap();
        assert_ne!(p, q);
        assert!(super::candidates(4590)[..3].contains(&p), "a stable port, not a random one");
    }
}

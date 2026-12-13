//! Optional add-ons that are downloaded on demand, so the app itself stays small.
//!
//! Every download is pinned: a fixed https URL, the archive's SHA-256, and each kept file's own
//! SHA-256. Anything that doesn't match is discarded. Only the listed files are ever extracted,
//! by their own names (never paths from the archive), and files are re-checked when read.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct Module {
    pub id: &'static str,
    url: &'static str,
    sha256: &'static str,
    max_bytes: u64,
    /// (file name inside the archive's folder, SHA-256)
    files: &'static [(&'static str, &'static str)],
}

/// AnimeJaNai V3 upscaling models by the-database, CC BY-NC-SA 4.0 (personal use).
/// https://github.com/the-database/mpv-upscale-2x_animejanai
pub const ANIMEJANAI: Module = Module {
    id: "animejanai",
    url: "https://github.com/the-database/mpv-upscale-2x_animejanai/releases/download/3.0.0/2x_AnimeJaNai_HD_V3_ModelsOnly.zip",
    sha256: "50eefb2b657a19934f33ca002ab8f701b5c960566bd54b23f658bdeb19d7788f",
    max_bytes: 32 << 20,
    files: &[
        ("2x_AnimeJaNai_HD_V3_Compact.onnx", "053178394c0962bab3c2a6d3262d6d96a1a944eee2fcad31cad7ec22034a8898"),
        ("2x_AnimeJaNai_HD_V3_UltraCompact.onnx", "1d270c7f7d9a09bb3af59cca4f79e1554c429c804255dccef0963d263f843c22"),
        ("2x_AnimeJaNai_HD_V3_SuperUltraCompact.onnx", "f6bbfbed502b8d300ee9d678d2c277d4b56235c36d053c3a1a41be060c54c0e6"),
        ("2x_AnimeJaNai_HD_V3Sharp1_Compact.onnx", "15258aa92f53ed55c6cf488b30f527a8087ebca929535a4dd33b410f5fa87de6"),
        ("2x_AnimeJaNai_HD_V3Sharp1_UltraCompact.onnx", "a01e4f262f68708639dfd7fabdb971c2d467d616a3cb9293692fc9610b4e0ab4"),
        ("2x_AnimeJaNai_HD_V3Sharp1_SuperUltraCompact.onnx", "bcf1e3320eb7181f7f3e25901d5f7a681b1ab8a212df4be613ca7da109d960f7"),
        ("2x_AnimeJaNai_SD_V1beta34_Compact.onnx", "d361a6eff99b9dbfe138670514bd84191f8e0b288085ab397d3ed8d3e03e52dc"),
    ],
};

/// Real-ESRGAN AnimeVideo v3 (4×) by xinntao, BSD-3-Clause. A single file, not an archive.
/// https://github.com/xinntao/Real-ESRGAN
pub const REALESRGAN: Module = Module {
    id: "realesrgan",
    url: "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesr-animevideov3.pth",
    sha256: "b8a8376811077954d82ca3fcf476f1ac3da3e8a68a4f4d71363008000a18b75d",
    max_bytes: 4 << 20,
    files: &[("realesr-animevideov3.pth", "b8a8376811077954d82ca3fcf476f1ac3da3e8a68a4f4d71363008000a18b75d")],
};

/// ffmpeg 9.1 (Gyan's Windows "essentials" build, the one ffmpeg.org links to), GPL-3.0. Downloaded
/// from upstream on request and run as a separate program, only to convert audio the player can't
/// decode. https://github.com/GyanD/codexffmpeg
pub const FFMPEG: Module = Module {
    id: "ffmpeg",
    url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
    sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    max_bytes: 130 << 20,
    files: &[
        ("ffmpeg.exe", "ed8f66cb877087a96f5bbb40a2944f0e764f2ad8870d5cb647360d912e62bc07"),
        ("LICENSE", "8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903"),
    ],
};

const ALL: &[&Module] = &[&ANIMEJANAI, &REALESRGAN, &FFMPEG];

fn find(id: &str) -> Result<&'static Module, String> {
    ALL.iter().copied().find(|m| m.id == id).ok_or_else(|| format!("unknown module {id}"))
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn installed(root: &Path, id: &str) -> Result<bool, String> {
    let m = find(id)?;
    let dir = root.join(m.id);
    Ok(m.files.iter().all(|(name, _)| dir.join(name).is_file()))
}

pub fn install(root: &Path, id: &str) -> Result<(), String> {
    // Upscaling and the ffmpeg audio fix are Windows builds; on Android, Media3 decodes the audio.
    if cfg!(target_os = "android") {
        return Err("Modules are desktop-only.".into());
    }
    let m = find(id)?;
    let mut zip = Vec::new();
    ureq::get(m.url)
        .call()
        .map_err(|e| format!("download failed: {e}"))?
        .into_reader()
        .take(m.max_bytes + 1)
        .read_to_end(&mut zip)
        .map_err(|e| format!("download failed: {e}"))?;
    if zip.len() as u64 > m.max_bytes {
        return Err("download is larger than expected; refused".into());
    }
    unpack(root, m, &zip)
}

/// Checks the archive, extracts only the pinned files into a temp folder, then swaps it in.
fn unpack(root: &Path, m: &Module, zip: &[u8]) -> Result<(), String> {
    if hex(zip) != m.sha256 {
        return Err("download doesn't match the expected file (checksum mismatch); refused".into());
    }
    let tmp = root.join(format!(".{}-installing", m.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        // A single-file module: the download is the file (its pin is the same checksum).
        if let [(name, sha)] = m.files {
            if *sha == m.sha256 {
                return std::fs::write(tmp.join(name), zip).map_err(|e| e.to_string());
            }
        }
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
        for (name, sha) in m.files {
            let entry = archive
                .file_names()
                .filter_map(|n| n.ok().map(|n| n.into_owned()))
                .find(|n| n.rsplit('/').next() == Some(*name))
                .ok_or_else(|| format!("{name} is missing from the download"))?;
            let mut f = archive.by_name(&entry).map_err(|e| e.to_string())?;
            let mut data = Vec::new();
            f.by_ref().take(m.max_bytes).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if hex(&data) != *sha {
                return Err(format!("{name} doesn't match its checksum; refused"));
            }
            std::fs::write(tmp.join(name), data).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let dir = root.join(m.id);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())
}

pub fn uninstall(root: &Path, id: &str) -> Result<(), String> {
    let m = find(id)?;
    match std::fs::remove_dir_all(root.join(m.id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// A module file's bytes, re-checked against its pin (a file changed on disk is refused).
pub fn file(root: &Path, id: &str, name: &str) -> Result<Vec<u8>, String> {
    let m = find(id)?;
    let (_, sha) = m.files.iter().find(|(n, _)| *n == name).ok_or("not a file of this module")?;
    let data = std::fs::read(root.join(m.id).join(name)).map_err(|_| "module not installed".to_string())?;
    if hex(&data) != *sha {
        return Err(format!("{name} was modified on disk; reinstall the module"));
    }
    Ok(data)
}

/// A module file's path, after checking it against its pin (for programs, which run from disk).
pub fn verified_path(root: &Path, id: &str, name: &str) -> Result<PathBuf, String> {
    let m = find(id)?;
    let (_, sha) = m.files.iter().find(|(n, _)| *n == name).ok_or("not a file of this module")?;
    let path = root.join(m.id).join(name);
    let mut f = std::fs::File::open(&path).map_err(|_| "module not installed".to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != *sha {
        return Err(format!("{name} was modified on disk; reinstall the module"));
    }
    Ok(path)
}

pub fn root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    app.path().app_local_data_dir().map(|d| d.join("modules")).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_tampered_download_and_unknown_files() {
        let root = std::env::temp_dir().join("imu-modules-test");
        let _ = std::fs::remove_dir_all(&root);
        assert!(unpack(&root, &ANIMEJANAI, b"not the real zip").unwrap_err().contains("checksum"));
        assert!(!root.join("animejanai").exists());
        assert!(file(&root, "animejanai", "../../secret.txt").is_err());
        assert!(find("nope").is_err());
    }

    /// cargo test --lib modules::tests::live_ffmpeg -- --ignored
    #[test]
    #[ignore = "downloads 120 MB"]
    fn live_ffmpeg() {
        let root = std::env::temp_dir().join("imu-modules-live-ffmpeg");
        let _ = std::fs::remove_dir_all(&root);
        install(&root, "ffmpeg").unwrap();
        assert!(verified_path(&root, "ffmpeg", "ffmpeg.exe").is_ok());
        assert_eq!(std::fs::read_dir(root.join("ffmpeg")).unwrap().count(), 2, "only ffmpeg.exe and LICENSE");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// cargo test --lib modules::tests::live -- --ignored
    /// cargo test --lib modules::tests::live_single -- --ignored
    #[test]
    #[ignore = "downloads 2.5 MB"]
    fn live_single() {
        let root = std::env::temp_dir().join("imu-modules-live-single");
        let _ = std::fs::remove_dir_all(&root);
        install(&root, "realesrgan").unwrap();
        assert!(installed(&root, "realesrgan").unwrap());
        assert_eq!(file(&root, "realesrgan", "realesr-animevideov3.pth").unwrap().len(), 2504012);
        uninstall(&root, "realesrgan").unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "downloads 24 MB"]
    fn live() {
        let root = std::env::temp_dir().join("imu-modules-live");
        let _ = std::fs::remove_dir_all(&root);
        install(&root, "animejanai").unwrap();
        assert!(installed(&root, "animejanai").unwrap());
        let model = file(&root, "animejanai", "2x_AnimeJaNai_HD_V3_SuperUltraCompact.onnx").unwrap();
        assert_eq!(model.len(), std::fs::metadata(root.join("animejanai/2x_AnimeJaNai_HD_V3_SuperUltraCompact.onnx")).unwrap().len() as usize);
        assert_eq!(std::fs::read_dir(root.join("animejanai")).unwrap().count(), ANIMEJANAI.files.len(), "nothing else extracted");
        std::fs::write(root.join("animejanai/2x_AnimeJaNai_HD_V3_Compact.onnx"), b"tampered").unwrap();
        assert!(file(&root, "animejanai", "2x_AnimeJaNai_HD_V3_Compact.onnx").unwrap_err().contains("modified"));
        uninstall(&root, "animejanai").unwrap();
        assert!(!installed(&root, "animejanai").unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }
}

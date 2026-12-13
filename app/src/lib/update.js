// Android: is there a newer APK on GitHub? Every push to main publishes one
// (.github/workflows/release.yml), versioned major.minor.<run number>.
import { getVersion } from "@tauri-apps/api/app";

const LATEST = "https://api.github.com/repos/KrysGG/Imu/releases/latest";

/** 1 if version a is newer than b, -1 if older, 0 if equal ("0.1.12" style). */
export function compare(a, b) {
  const x = a.split(".").map(Number);
  const y = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0) ? 1 : -1;
  return 0;
}

/** { version, url } of a newer release's APK, or null (none, or GitHub unreachable). */
export async function checkUpdate() {
  try {
    const [mine, res] = await Promise.all([getVersion(), fetch(LATEST, { headers: { Accept: "application/vnd.github+json" } })]);
    if (!res.ok) return null;
    const r = await res.json();
    const version = r.tag_name.replace(/^v/, "");
    const apk = r.assets?.find((a) => a.name.endsWith(".apk"));
    return apk && compare(version, mine) > 0 ? { version, url: apk.browser_download_url } : null;
  } catch {
    return null;
  }
}

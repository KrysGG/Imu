/** The Android build (Tauri's Android WebView says so in its user agent). Desktop-only features check this. */
export const android = /Android/i.test(navigator.userAgent);

// Subtitle files (SRT or WebVTT) to cues. Text only: tags and ASS overrides are stripped, so a
// subtitle file can never inject markup into the page.

const TIME = /(?:(\d+):)?(\d{1,2}):(\d{2})[,.](\d{1,3})/;
const secs = (m) => +(m[1] ?? 0) * 3600 + +m[2] * 60 + +m[3] + +m[4].padEnd(3, "0") / 1000;

/** @returns {{start: number, end: number, text: string}[]} sorted by start */
export function parseSubs(raw) {
  const cues = [];
  for (const block of raw.replace(/^﻿/, "").replace(/\r/g, "").split(/\n{2,}/)) {
    const lines = block.split("\n");
    const at = lines.findIndex((l) => l.includes("-->"));
    if (at < 0) continue;
    const [a, b] = lines[at].split("-->");
    const s = a.match(TIME);
    const e = b?.match(TIME);
    if (!s || !e) continue;
    const text = lines
      .slice(at + 1)
      .join("\n")
      .replace(/<[^>]*>/g, "")
      .replace(/\{\\[^}]*\}/g, "")
      .replace(/&nbsp;/g, " ")
      .replace(/&amp;/g, "&")
      .replace(/&lt;/g, "<")
      .replace(/&gt;/g, ">")
      .trim();
    if (text) cues.push({ start: secs(s), end: secs(e), text });
  }
  return cues.sort((x, y) => x.start - y.start);
}

/** The text showing at time t. */
export const cueAt = (cues, t) =>
  cues
    .filter((c) => c.start <= t && t < c.end)
    .map((c) => c.text)
    .join("\n");

/** Subtitle files are often not UTF-8 (older SRTs are usually Windows-1252). */
export function decode(bytes) {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}

// [code, name, other spellings addons use]
export const LANGS = [
  ["eng", "English", "en english"],
  ["spa", "Spanish", "es sp es-419 spanish español"],
  ["por", "Portuguese", "pt portuguese"],
  ["pob", "Portuguese (Brazil)", "pt-br ptbr brazilian"],
  ["fre", "French", "fr fra french français"],
  ["ger", "German", "de deu german deutsch"],
  ["ita", "Italian", "it italian"],
  ["rus", "Russian", "ru russian"],
  ["ara", "Arabic", "ar arabic"],
  ["jpn", "Japanese", "ja japanese"],
  ["chi", "Chinese", "zh zho chinese"],
  ["kor", "Korean", "ko korean"],
  ["ind", "Indonesian", "id indonesian"],
  ["vie", "Vietnamese", "vi vietnamese"],
  ["tur", "Turkish", "tr turkish"],
  ["pol", "Polish", "pl polish"],
];

/** An addon's language tag to one of LANGS' codes (or itself, lowercased, if unknown). */
export function langKey(l) {
  const k = String(l ?? "").trim().toLowerCase();
  return LANGS.find(([code, name, more]) => k === code || k === name.toLowerCase() || more.split(" ").includes(k))?.[0] ?? k;
}
const names = new Intl.DisplayNames(["en"], { type: "language" });
export function langName(l) {
  const k = langKey(l);
  const known = LANGS.find(([c]) => c === k)?.[1];
  if (known) return known;
  try {
    return names.of(k) ?? l; // "ben" → "Bangla", "zht" stays as is
  } catch {
    return l || "Unknown";
  }
}

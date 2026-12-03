// node --test src/lib/subs.test.js
import test from "node:test";
import assert from "node:assert/strict";
import { parseSubs, cueAt, langKey, decode } from "./subs.js";

test("parses SRT and strips markup", () => {
  const srt = "﻿1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hello</i> {\\an8}there\r\n\r\n2\r\n00:01:02,000 --> 00:01:04,250\r\nTwo\r\nlines\r\n";
  const c = parseSubs(srt);
  assert.deepEqual(c, [
    { start: 1.5, end: 3, text: "Hello there" },
    { start: 62, end: 64.25, text: "Two\nlines" },
  ]);
  assert.equal(cueAt(c, 2), "Hello there");
  assert.equal(cueAt(c, 10), "");
});

test("parses WebVTT with hours and settings", () => {
  const vtt = "WEBVTT\n\nNOTE x\n\n01:00:00.000 --> 01:00:01.000 align:start\n<script>alert(1)</script>Hi &amp; bye";
  assert.deepEqual(parseSubs(vtt), [{ start: 3600, end: 3601, text: "alert(1)Hi & bye" }]);
});

test("language tags and encodings", () => {
  assert.equal(langKey("en"), "eng");
  assert.equal(langKey("English"), "eng");
  assert.equal(langKey("pt-BR"), "pob");
  assert.equal(langKey("xyz"), "xyz");
  assert.equal(decode(new Uint8Array([0x63, 0x61, 0x66, 0xe9])), "café"); // Windows-1252
});

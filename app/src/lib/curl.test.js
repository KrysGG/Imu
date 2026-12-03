// Run: node --test src/lib/curl.test.js
import { test } from "node:test";
import assert from "node:assert/strict";
import { geometry } from "./curl.js";

const sheet = { hinge: 0.25, y1: 0.05, x2: 0.75, y2: 0.95 };
const aspect = 0.6;
const auto = { auto: true };

test("flat at rest: fold lies past the far edge, no shadow", () => {
  const c = geometry(sheet, aspect, 0, auto);
  assert.ok(c.axisX > sheet.x2);
  assert.equal(c.lift, 0);
});

test("mid-turn: fold crosses the sheet, lifts, and the corner stays within reach of the hinge", () => {
  const c = geometry(sheet, aspect, 0.5, auto);
  assert.ok(c.axisX > sheet.hinge - 0.2 && c.axisX < sheet.x2, `axisX ${c.axisX}`);
  assert.ok(c.lift > 0.9);
  assert.ok(c.radius > 0.01);
  assert.ok(Math.abs(Math.hypot(c.nx, c.ny) - 1) < 1e-6);
});

test("fold moves steadily toward the hinge as the turn progresses", () => {
  let prev = Infinity;
  for (let t = 0.05; t <= 0.95; t += 0.05) {
    const c = geometry(sheet, aspect, t, auto);
    assert.ok(c.axisX < prev + 1e-6, `t=${t}`);
    prev = c.axisX;
  }
});

test("a level drag folds straight; lifting the finger tilts the fold", () => {
  const level = geometry(sheet, aspect, 0.3, { held: true, grabY: 0.5, fingerDy: 0 });
  const lifted = geometry(sheet, aspect, 0.3, { held: true, grabY: 0.9, fingerDy: -0.2 });
  assert.ok(Math.abs(level.ny) < 1e-6, "level drag folds straight");
  assert.ok(Math.abs(lifted.ny) > 0.1, "lifted corner folds diagonally");
});

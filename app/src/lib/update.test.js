// node --test src/lib/update.test.js
import test from "node:test";
import assert from "node:assert/strict";
import { compare } from "./update.js";

test("compare versions", () => {
  assert.equal(compare("0.1.12", "0.1.9"), 1); // numeric, not string order
  assert.equal(compare("0.1.9", "0.1.12"), -1);
  assert.equal(compare("0.2.0", "0.1.99"), 1);
  assert.equal(compare("0.1.5", "0.1.5"), 0);
});

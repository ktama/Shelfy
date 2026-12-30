import assert from "node:assert/strict";
import { test } from "node:test";

import { isComposing } from "../src/lib/keys.ts";

test("変換中のキーを見分ける", () => {
  assert.equal(isComposing({ isComposing: true, keyCode: 13 }), true);
  assert.equal(isComposing({ isComposing: false, keyCode: 229 }), true);
});

test("変換していないときの Enter と Escape は操作として通す", () => {
  assert.equal(isComposing({ isComposing: false, keyCode: 13 }), false);
  assert.equal(isComposing({ isComposing: false, keyCode: 27 }), false);
});

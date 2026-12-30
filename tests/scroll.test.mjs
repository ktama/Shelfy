import assert from "node:assert/strict";
import { test } from "node:test";

import { scrollToReveal } from "../src/lib/scroll.ts";

test("見えている行ではスクロールしない", () => {
  assert.equal(scrollToReveal(100, 144, 50, 400), 50);
  assert.equal(scrollToReveal(50, 94, 50, 400), 50, "上端ちょうど");
  assert.equal(scrollToReveal(406, 450, 50, 400), 50, "下端ちょうど");
});

test("下に外れた行は、下端に揃うところまで送る", () => {
  assert.equal(scrollToReveal(440, 484, 0, 400), 84);
});

test("上に外れた行は、上端に揃うところまで戻す", () => {
  assert.equal(scrollToReveal(44, 88, 200, 400), 44);
});

test("一覧より高い行は、先頭を見せる", () => {
  assert.equal(scrollToReveal(100, 160, 0, 40), 100);
});

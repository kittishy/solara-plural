const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const script = readFileSync(path.resolve(__dirname, "../server/src/pwa-register.js"), "utf8");

test("private previews close when switching apps or navigating away without a worker", () => {
  const preview = { open: true };
  const document = new EventTarget();
  document.querySelectorAll = selector => {
    assert.equal(selector, "details.private-preview[open]");
    return [preview];
  };
  const window = new EventTarget();
  vm.runInNewContext(script, { document, window, navigator: {} });
  document.hidden = false;
  document.dispatchEvent(new Event("visibilitychange"));
  assert.equal(preview.open, true);
  document.hidden = true;
  document.dispatchEvent(new Event("visibilitychange"));
  assert.equal(preview.open, false);
  preview.open = true;
  window.dispatchEvent(new Event("pagehide"));
  assert.equal(preview.open, false);
});

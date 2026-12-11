// Destructive synthetic QA only. Never point this probe at the public Solara app.
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");
const { chromium } = require("../../../rust/target/browser-qa/node_modules/playwright");

async function main() {
  const origin = process.argv[2] || "http://127.0.0.1:39180";
  assert.ok(["http://127.0.0.1:39180", "https://solara-rust-db-qa2.vercel.app"].includes(origin));
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext();
    const credentials = { name: "Synthetic import QA", email: `${randomUUID()}@example.invalid`, password: randomUUID() };
    for (const path of ["/api/register", "/api/auth/login"]) {
      const response = await context.request.post(origin + path, { data: credentials });
      assert.ok(response.ok(), `${path}: ${response.status()}`);
    }
    const page = await context.newPage();
    await page.goto(origin + "/en/settings/import");
    const name = "Synthetic import " + randomUUID();
    const bundle = JSON.stringify({ members: [{ name }], padding: "" });
    const total = 16 * 1024 * 1024;
    const text = bundle.replace('"padding":""', `"padding":"${"x".repeat(total - Buffer.byteLength(bundle))}"`);
    assert.equal(Buffer.byteLength(text), total);
    await page.locator("#import-json").evaluate((input, value) => {
      input.value = value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }, text);
    const requests = [];
    page.on("request", request => {
      if (request.method() === "PUT" && request.url().startsWith(origin + "/api/import/uploads/")) {
        requests.push(request.postDataBuffer().length);
      }
    });
    const completed = page.waitForResponse(response => response.url().startsWith(origin + "/api/import/uploads/") &&
      (response.status() >= 400 || response.url().endsWith("/complete")), { timeout: 120000 });
    await page.getByRole("button", {name: "Import", exact: true}).click();
    const response = await completed;
    assert.equal(response.status(), 200, `Upload ${response.request().method()} ${new URL(response.url()).pathname.split('/').pop()}: ${response.status()}`);
    assert.equal((await response.json()).data.imported, 1);
    assert.equal(requests.length, 16);
    assert.ok(Math.max(...requests) < 4_500_000);
    const proof = await page.evaluate(async ({completeUrl, name}) => {
      const replay = await fetch(completeUrl, {method: "POST", headers: {"content-type":"application/json"}, body:"{}"});
      const exported = await fetch("/api/export");
      return { replay: replay.status, reported: (await replay.json()).data?.imported,
        exported: exported.status, persisted: (await exported.json()).members?.filter(member => member.name === name).length };
    }, {completeUrl: response.url(), name});
    assert.deepEqual(proof, {replay: 200, reported: 1, exported: 200, persisted: 1});
    console.log(`PASS ${origin}: ${total} bytes, ${requests.length} chunks, largest request ${Math.max(...requests)} bytes; one persisted member`);
  } finally {
    await browser.close();
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });

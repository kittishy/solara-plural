import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

// The certificate is public, pinned to the distributed TWA, independent of server env.
export const fingerprint = "3F:2E:08:B7:60:91:E0:2B:58:75:F3:98:D6:81:CF:71:EB:17:B7:23:C6:A6:9E:EB:8F:4A:E8:AC:D5:9E:98:A1";

export async function verify(origin, request = fetch) {
  const base = new URL(origin);
  if (base.hostname !== "127.0.0.1" || base.protocol !== "http:") {
    assert.equal(base.protocol, "https:");
  }
  assert.equal(base.href, base.origin + "/", "Supply only the deployment origin");
  async function get(path, type) {
    const response = await request(new URL(path, base), {
      redirect: "manual", cache: "no-store", signal: AbortSignal.timeout(15000)
    });
    assert.equal(response.status, 200, path);
    assert.match(response.headers.get("content-type") || "", type, path);
    return response;
  }
  const json = async path => (await get(path, /^application\/(json|manifest\+json)\b/i)).json();
  assert.equal(await (await get("/health", /^text\/plain/)).text(), "ok");
  const ready = await request(new URL("/ready", base), {
    redirect: "manual", cache: "no-store", signal: AbortSignal.timeout(8000)
  });
  assert.equal(ready.status, 200, "Database readiness");
  const links = await json("/.well-known/assetlinks.json");
  assert.ok(links.some(({relation, target}) =>
    relation?.includes("delegate_permission/common.handle_all_urls") &&
    target?.namespace === "android_app" && target.package_name === "com.solara.plural" &&
    target.sha256_cert_fingerprints?.includes(fingerprint)), "Installed TWA certificate missing");
  const manifest = await json("/manifest.json");
  assert.equal(manifest.id, "/?source=pwa");
  assert.equal(manifest.start_url, manifest.id);
  assert.equal(manifest.scope, "/");
  for (const size of [192, 512]) await get("/icons/icon-" + size + ".png", /^image\/png/);
  const worker = await get("/service-worker.js", /javascript/);
  assert.match(await worker.text(), /solara-rust-v13/);
  assert.match(await (await get("/offline.html", /^text\/html/)).text(), /Tentar novamente/);
  assert.match(await (await get("/pwa-register.js", /javascript/)).text(), /service-worker\.js/);
  const login = await get("/pt-BR/login", /^text\/html/);
  assert.match(await login.text(), /pwa-register\.js/);
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  await verify(process.argv[2]);
  console.log("Rust, PWA and TWA public checks passed");
}

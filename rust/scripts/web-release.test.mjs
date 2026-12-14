import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { verify, fingerprint } from "./web-release.mjs";

const url = "https://candidate.example";
const json = value => Response.json(value);
function fixture({ pathname }) {
  const response = (body, type) => new Response(body, { headers: { "content-type": type } });
  switch (pathname) {
    case "/ready": return new Response(null);
    case "/health": return new Response("ok");
    case "/.well-known/assetlinks.json": return json([{
      relation: ["delegate_permission/common.handle_all_urls"],
      target: { namespace: "android_app", package_name: "com.solara.plural",
        sha256_cert_fingerprints: [fingerprint] }
    }]);
    case "/manifest.json": return json(JSON.parse(readFileSync(new URL("../../public/manifest.json", import.meta.url))));
    case "/icons/icon-192.png":
    case "/icons/icon-512.png": return response("", "image/png");
    case "/service-worker.js": return response("solara-rust-v13", "text/javascript");
    case "/pwa-register.js": return response("/service-worker.js", "text/javascript");
    case "/offline.html": return response("Tentar novamente", "text/html");
    case "/pt-BR/login": return response("pwa-register.js", "text/html");
    default: throw new Error(pathname);
  }
}

test("retains the installed TWA and original manifest identity", () => verify(url, fixture));
for (const [label, path, bad] of [
  ["database unavailable", "/ready", () => new Response(null, { status: 503 })],
  ["empty association", "/.well-known/assetlinks.json", () => json([])],
  ["redirected association", "/.well-known/assetlinks.json", () => Response.redirect(url)],
  ["legacy worker", "/service-worker.js", () => new Response("solara-v12", {headers:{"content-type":"text/javascript"}})],
  ["health-only server", "/manifest.json", () => new Response("", { status: 404 })],
  ["new app ID", "/manifest.json", () => json({ id: "/" })],
]) {
  test("rejects " + label, async () => {
    await assert.rejects(verify(url, u => u.pathname === path ? bad() : fixture(u)), assert.AssertionError);
  });
}

test("permits HTTP only for the local restoration rehearsal", async () => {
  await verify("http://127.0.0.1:39192", fixture);
  await assert.rejects(verify("http://candidate.example", fixture), assert.AssertionError);
});

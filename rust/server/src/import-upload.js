"use strict";

async function uploadBundle(bytes, id, send = fetch) {
  const size = 1024 * 1024;
  if (bytes.length > 16 * size) throw new RangeError("Maximum: 16 MiB");
  const base = `/api/import/uploads/${id}`;
  async function request(path, method, body) {
    const response = await send(base + path, {
      method,
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return response;
  }
  for (let start = 0; start < bytes.length; start += size) {
    const part = bytes.subarray(start, start + size);
    let binary = "";
    for (let i = 0; i < part.length; i += 8192) {
      binary += String.fromCharCode(...part.subarray(i, i + 8192));
    }
    await request(`/${start / size}`, "PUT", { chunk: btoa(binary), totalBytes: bytes.length });
  }
  const response = await request("/complete", "POST", {});
  return (await response.json()).data;
}

if (typeof module !== "undefined") module.exports = { uploadBundle };

if (typeof document !== "undefined") {
  const input = document.getElementById("import-json");
  const form = input.form;
  const status = document.getElementById("import-upload-status");
  let uploadId;
  input.addEventListener("input", () => { uploadId = undefined; });
  form.addEventListener("submit", async event => {
    const bytes = new TextEncoder().encode(input.value);
    if (bytes.length <= 512 * 1024) return; // Keep the existing SSR form for small bundles.
    event.preventDefault();
    const button = form.querySelector("button");
    if (button.disabled) return;
    button.disabled = true;
    input.readOnly = true;
    status.textContent = "…";
    try {
      uploadId ??= crypto.randomUUID();
      const summary = await uploadBundle(bytes, uploadId);
      const labels = status.dataset;
      status.textContent = `${labels.success} ${labels.imported}: ${summary.imported} · ${labels.updated}: ${summary.updated} · ${labels.skipped}: ${summary.skipped}`;
    } catch (error) {
      status.textContent = error.message;
    } finally {
      input.readOnly = false;
      button.disabled = false;
    }
  });
}

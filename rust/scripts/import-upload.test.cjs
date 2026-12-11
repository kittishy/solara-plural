const { test } = require("node:test");
const assert = require("node:assert/strict");
const { uploadBundle } = require("../server/src/import-upload.js");

test("sends exactly 16 MiB in ordered, byte-preserving requests under the platform limit", async () => {
  const source = new Uint8Array(16 * 1024 * 1024);
  source.forEach((_, i) => { source[i] = i % 251; });
  const chunks = [];
  const result = await uploadBundle(source, "synthetic-id", async (url, init) => {
    const body = JSON.parse(init.body);
    assert.ok(Buffer.byteLength(init.body) < 4_500_000);
    if (init.method === "PUT") {
      assert.equal(url, `/api/import/uploads/synthetic-id/${chunks.length}`);
      assert.equal(body.totalBytes, source.length);
      chunks.push(Buffer.from(body.chunk, "base64"));
      return Response.json({success: true});
    }
    assert.equal(url, "/api/import/uploads/synthetic-id/complete");
    assert.equal(init.method, "POST");
    return Response.json({success: true, data: {imported: 1}});
  });
  assert.equal(chunks.length, 16);
  assert.deepEqual(Buffer.concat(chunks), Buffer.from(source));
  assert.equal(result.imported, 1);
});

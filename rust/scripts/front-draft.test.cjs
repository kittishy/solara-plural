const { test } = require("node:test");
const assert = require("node:assert/strict");
const { DRAFT_KEY_PREFIX, parseStoredDraft, sameDraftValues, decideRestore } = require("../server/src/front-draft.js");

const DRAFT = {
  memberIds: ["m1", "m2"],
  tiers: { m1: "primary", m2: "cofront" },
  note: "rascunho erro de rede",
  expectedFrontId: null,
  expectedFrontSignature: null,
};

test("parseStoredDraft accepts a well-formed draft and rejects junk", () => {
  assert.deepEqual(parseStoredDraft(JSON.stringify(DRAFT)), DRAFT);
  assert.equal(parseStoredDraft("not json"), null);
  assert.equal(parseStoredDraft(null), null);
  assert.equal(parseStoredDraft(JSON.stringify({ ...DRAFT, memberIds: "m1" })), null);
  assert.equal(parseStoredDraft(JSON.stringify({ ...DRAFT, tiers: { m1: 3 } })), null);
  assert.equal(parseStoredDraft(JSON.stringify({ ...DRAFT, note: 42 })), null);
  assert.equal(
    parseStoredDraft(JSON.stringify({ ...DRAFT, expectedFrontId: 7 })),
    null,
  );
});

test("sameDraftValues ignores member/tier ordering, compares content", () => {
  assert.equal(
    sameDraftValues(DRAFT, { ...DRAFT, memberIds: ["m2", "m1"], tiers: { m2: "cofront", m1: "primary" } }),
    true,
  );
  assert.equal(sameDraftValues(DRAFT, { ...DRAFT, note: "outra nota" }), false);
  assert.equal(sameDraftValues(DRAFT, { ...DRAFT, memberIds: ["m1"] }), false);
  assert.equal(sameDraftValues(DRAFT, { ...DRAFT, tiers: { m1: "guest" } }), false);
});

test("decideRestore: none without stored, clear when server already shows it, else restore", () => {
  const rendered = { memberIds: ["m1"], tiers: {}, note: "", expectedFrontId: null, expectedFrontSignature: null };
  assert.equal(decideRestore(null, rendered), "none");
  assert.equal(decideRestore(DRAFT, { ...DRAFT, memberIds: ["m2", "m1"] }), "clear");
  // Failed offline submit: server still renders the empty draft -> restore.
  assert.equal(decideRestore(DRAFT, rendered), "restore");
  // Another tab saved meanwhile: rendered differs -> restore (the restored
  // expectations then yield the server's 409 DraftConflict on submit).
  assert.equal(
    decideRestore(DRAFT, { ...rendered, note: "vencedor", expectedFrontId: "f1" }),
    "restore",
  );
});

test("draft key is namespaced per path (locale included)", () => {
  assert.ok(DRAFT_KEY_PREFIX.startsWith("solara.front-draft:"));
});

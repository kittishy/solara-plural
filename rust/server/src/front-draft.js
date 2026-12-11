"use strict";

// Front-editor draft recovery after a network error (TS parity): in TS the
// editor is client-side state, so a failed mutation leaves the draft on
// screen for retry. The SSR form submits by navigation instead; an offline
// submit never commits a history entry (back lands on the previous page)
// and the typed draft would be lost. This script persists the editor draft
// to sessionStorage on submit (tab-scoped, origin-only, never sent
// anywhere except the user's own form POST) and restores it on the next
// load of the front page in this tab — including the CAS expectations the
// draft was based on, so a draft overtaken by another tab/device still
// loses with the server's 409 DraftConflict render instead of silently
// overwriting the winning front. When the rendered server draft already
// equals the stored one (successful save redirect, or the server's own
// conflict re-render), the stored copy is cleared instead of restored.
//
// Account binding: sessionStorage survives logout/login in the same tab, so
// the storage key embeds the hidden `draft_scope` (the session owner's
// system id rendered by the server). A draft saved by account A is stored
// under A's key only; account B loading the editor in the same tab finds
// no B key, never restores A's values, and removes sibling keys for this
// path (other accounts' leftovers and the pre-scope legacy key). An empty
// scope fails closed: nothing is persisted or restored.

const DRAFT_KEY_PREFIX = "solara.front-draft:";

// Storage key for one account's draft on one path, or null without a scope.
function draftStorageKey(pathname, scope) {
  if (!scope) return null;
  return DRAFT_KEY_PREFIX + pathname + ":" + scope;
}

// Keys for this path that are not `ownKey`: other accounts' scoped keys
// and the unscoped legacy key. Used to clean up after account switches.
function keysToClean(existingKeys, pathname, ownKey) {
  const scopedPrefix = DRAFT_KEY_PREFIX + pathname + ":";
  const legacyKey = DRAFT_KEY_PREFIX + pathname;
  return existingKeys.filter(
    (key) => key !== ownKey && (key === legacyKey || key.startsWith(scopedPrefix)),
  );
}

function isStringArray(value) {
  return Array.isArray(value) && value.every((item) => typeof item === "string");
}

function parseStoredDraft(json) {
  let parsed;
  try {
    parsed = JSON.parse(json);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object") return null;
  const { memberIds, tiers, note, expectedFrontId, expectedFrontSignature } = parsed;
  if (!isStringArray(memberIds) || typeof note !== "string") return null;
  if (!tiers || typeof tiers !== "object" || Array.isArray(tiers)) return null;
  if (!Object.values(tiers).every((v) => typeof v === "string")) return null;
  const nullable = (v) => (v === null || v === undefined ? null : typeof v === "string" ? v : undefined);
  const expectedId = nullable(expectedFrontId);
  const expectedSignature = nullable(expectedFrontSignature);
  if (expectedId === undefined || expectedSignature === undefined) return null;
  return { memberIds, tiers, note, expectedFrontId: expectedId, expectedFrontSignature: expectedSignature };
}

function sortedEntries(tiers) {
  return Object.keys(tiers).sort().map((key) => [key, tiers[key]]);
}

function sameDraftValues(a, b) {
  return (
    [...a.memberIds].sort().join("\u0000") === [...b.memberIds].sort().join("\u0000") &&
    JSON.stringify(sortedEntries(a.tiers)) === JSON.stringify(sortedEntries(b.tiers)) &&
    a.note === b.note
  );
}

// "clear" when the server-rendered draft already carries the stored values
// (nothing to recover); "restore" otherwise (failed submit, reload, or the
// front moved on in another tab — the restored expectations then produce
// the server's conflict render on submit, preserving this draft there).
function decideRestore(stored, rendered) {
  if (!stored) return "none";
  return sameDraftValues(stored, rendered) ? "clear" : "restore";
}

if (typeof module !== "undefined") {
  module.exports = {
    DRAFT_KEY_PREFIX,
    draftStorageKey,
    keysToClean,
    parseStoredDraft,
    sameDraftValues,
    decideRestore,
  };
}

if (typeof document !== "undefined" && typeof sessionStorage !== "undefined") {
  const form = document.querySelector('form.editor input[name="expected_front_id"]')?.form;
  if (form) {
    const byName = (name, root = form) => root.querySelector(`[name="${name}"]`);
    const collect = () => {
      const order = [...form.querySelectorAll('input[name="member_order"]')].map((i) => i.value);
      const selects = [...form.querySelectorAll('select[name="member_tier"]')];
      const checked = new Set(
        [...form.querySelectorAll('input[name="member_id"]:checked')].map((i) => i.value),
      );
      const tiers = {};
      order.forEach((id, index) => {
        const value = selects[index]?.value || "";
        if (value) tiers[id] = value;
      });
      return {
        memberIds: order.filter((id) => checked.has(id)),
        tiers,
        note: byName("note")?.value || "",
        expectedFrontId: byName("expected_front_id").value || null,
        expectedFrontSignature: byName("expected_front_signature").value || null,
      };
    };
    const apply = (draft) => {
      form.querySelectorAll('input[name="member_id"]').forEach((input) => {
        input.checked = draft.memberIds.includes(input.value);
      });
      const order = [...form.querySelectorAll('input[name="member_order"]')].map((i) => i.value);
      const selects = [...form.querySelectorAll('select[name="member_tier"]')];
      order.forEach((id, index) => {
        if (selects[index]) selects[index].value = draft.tiers[id] || "";
      });
      const note = byName("note");
      if (note) note.value = draft.note;
      byName("expected_front_id").value = draft.expectedFrontId || "";
      byName("expected_front_signature").value = draft.expectedFrontSignature || "";
    };
    const key = draftStorageKey(location.pathname, byName("draft_scope")?.value || "");
    // Fail closed without a scope: no persistence, no restore, no cleanup.
    if (key) {
    // Drop other accounts' (and legacy unscoped) drafts for this path so a
    // previous account's values cannot linger in this tab's storage.
    try {
      keysToClean(Object.keys(sessionStorage), location.pathname, key).forEach((k) =>
        sessionStorage.removeItem(k),
      );
    } catch { /* storage unavailable: nothing to clean */ }
    form.addEventListener("submit", () => {
      try {
        sessionStorage.setItem(key, JSON.stringify(collect()));
      } catch {
        /* storage unavailable (private mode/quota): draft just is not kept */
      }
    });
    let stored = null;
    try {
      stored = parseStoredDraft(sessionStorage.getItem(key));
    } catch {
      stored = null;
    }
    const action = decideRestore(stored, collect());
    if (action === "clear") {
      try {
        sessionStorage.removeItem(key);
      } catch { /* ignore */ }
    } else if (action === "restore") {
      apply(stored);
    }
    }
  }
}

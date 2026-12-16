import { describe, expect, it } from "vitest";
import type { RecordItem } from "../types";
import {
  applyPollVote,
  buildMessageInput,
  countByFilter,
  emptyMessageDraft,
  filterMessages,
  formatMessageDate,
  isMessageItem,
  isMessageKind,
  parsePollOptions,
  pollPercent,
  pollTotal,
  canEditPoll,
  readPollOptions,
  readPollVotes,
  readSketch,
  sortMessages,
  splitVisibleMessages,
  validateMessageDraft,
  type MessageDraft,
} from "../messages-helpers";

const base: RecordItem = {
  id: "base",
  kind: "letter",
  title: "Carta",
  body: "Corpo",
  memberId: null,
  date: null,
  extra: {},
  createdAt: "2026-03-01T10:00:00.000Z",
  updatedAt: "2026-03-01T10:00:00.000Z",
};

function make(overrides: Partial<RecordItem> = {}): RecordItem {
  return { ...base, ...overrides, extra: overrides.extra ?? {} };
}

function draft(overrides: Partial<MessageDraft> = {}): MessageDraft {
  return { ...emptyMessageDraft("letter"), ...overrides };
}

describe("message kinds", () => {
  it("recognizes the five mailbox kinds and ignores organize records", () => {
    expect(isMessageKind("letter")).toBe(true);
    expect(isMessageKind("conditional")).toBe(true);
    expect(isMessageKind("event")).toBe(false);
    expect(isMessageItem(make({ kind: "poll" }))).toBe(true);
    expect(isMessageItem(make({ kind: "task" }))).toBe(false);
  });
});

describe("conditional visibility", () => {
  it("shows conditional messages only while the recipient is fronting", () => {
    const forA = make({ id: "cond-a", kind: "conditional", memberId: "a" });
    const forB = make({ id: "cond-b", kind: "conditional", memberId: "b" });
    const unassigned = make({
      id: "cond-none",
      kind: "conditional",
      memberId: null,
    });
    const letter = make({ id: "letter" });

    const forAFront = splitVisibleMessages(
      [forA, forB, unassigned, letter],
      ["a"],
    );
    expect(forAFront.visible.map((item) => item.id)).toEqual([
      "cond-a",
      "letter",
    ]);
    expect(forAFront.hiddenConditionalCount).toBe(2);

    const noFront = splitVisibleMessages([forA, letter], []);
    expect(noFront.visible.map((item) => item.id)).toEqual(["letter"]);
    expect(noFront.hiddenConditionalCount).toBe(1);
  });
});

describe("mailbox filters", () => {
  const items = [
    make({ id: "letter", kind: "letter" }),
    make({ id: "board", kind: "board" }),
    make({ id: "poll", kind: "poll" }),
    make({ id: "cond", kind: "conditional", memberId: "a" }),
  ];

  it("keeps the board out of the mailbox list and respects the front", () => {
    const all = filterMessages(items, "all", ["a"])
      .map((item) => item.id)
      .sort();
    expect(all).toEqual(["cond", "letter", "poll"]);
    expect(filterMessages(items, "poll", ["a"]).map((item) => item.id)).toEqual(
      ["poll"],
    );
    expect(filterMessages(items, "conditional", [])).toEqual([]);
  });

  it("counts visible mailbox items per filter", () => {
    const counts = countByFilter(items, ["a"]);
    expect(counts.all).toBe(3);
    expect(counts.letter).toBe(1);
    expect(counts.poll).toBe(1);
    expect(counts.thanks).toBe(0);
    expect(counts.conditional).toBe(1);
  });
});

describe("sortMessages", () => {
  it("pins board notes first, then newest dated notes, then undated ones", () => {
    const board = make({
      id: "board",
      kind: "board",
      date: "2026-02-01",
      updatedAt: "2026-02-01T00:00:00.000Z",
    });
    const old = make({
      id: "old",
      date: "2026-03-01",
      updatedAt: "2026-03-01T00:00:00.000Z",
    });
    const recent = make({
      id: "recent",
      date: "2026-03-10",
      updatedAt: "2026-03-10T00:00:00.000Z",
    });
    const undated = make({
      id: "undated",
      date: null,
      updatedAt: "2026-03-12T00:00:00.000Z",
    });

    expect(
      sortMessages([old, undated, recent, board]).map((item) => item.id),
    ).toEqual(["board", "recent", "old", "undated"]);
  });
});

describe("poll helpers", () => {
  it("blocks outdated poll editors when the poll changes or receives a vote", () => {
    const original = make({
      kind: "poll",
      extra: { options: ["Sim", "Não"], votes: {} },
    });
    expect(canEditPoll(original, original)).toBe(true);
    expect(canEditPoll(original, undefined)).toBe(false);
    expect(
      canEditPoll(original, {
        ...original,
        updatedAt: "2026-03-02T10:00:00.000Z",
      }),
    ).toBe(false);
    expect(
      canEditPoll(original, {
        ...original,
        extra: applyPollVote(original.extra, "Sim"),
      }),
    ).toBe(false);
  });
  it("parses one option per line, dedupes and caps at eight", () => {
    expect(parsePollOptions(" Café \n\nChá\ncafé\nSuco\n")).toEqual([
      "Café",
      "Chá",
      "Suco",
    ]);
    const nine = Array.from(
      { length: 9 },
      (_, index) => `Opção ${index + 1}`,
    ).join("\n");
    expect(parsePollOptions(nine)).toHaveLength(8);
  });

  it("reads stored options defensively", () => {
    expect(readPollOptions({ options: [" Sim ", "", 3, "Não"] })).toEqual([
      "Sim",
      "Não",
    ]);
    expect(readPollOptions({ options: "Sim" })).toEqual([]);
    expect(readPollOptions({})).toEqual([]);
  });

  it("sanitizes vote counts and never mutates the source extra", () => {
    expect(
      readPollVotes({
        votes: { sim: 2, nao: "3", zero: 0, neg: -1, frac: 1.9, bad: null },
      }),
    ).toEqual({ sim: 2, nao: 3, frac: 1 });

    const original = { votes: { sim: 2 }, anonymous: true };
    const next = applyPollVote(original, "sim");
    expect(readPollVotes(next)).toEqual({ sim: 3 });
    expect(readPollVotes(original)).toEqual({ sim: 2 });
    expect(next.anonymous).toBe(true);
    expect(readPollVotes(applyPollVote({}, "novo"))).toEqual({ novo: 1 });
  });

  it("computes anonymous totals and integer percentages", () => {
    expect(pollTotal({ a: 1, b: 3 })).toBe(4);
    expect(pollPercent({ a: 1, b: 3 }, "a")).toBe(25);
    expect(pollPercent({ a: 1, b: 3 }, "b")).toBe(75);
    expect(pollPercent({}, "a")).toBe(0);
  });
});

describe("sketch and pinned extras", () => {
  it("only accepts image data URLs as sketches", () => {
    expect(readSketch({ sketch: "data:image/png;base64,abc" })).toBe(
      "data:image/png;base64,abc",
    );
    expect(readSketch({ sketch: "https://example.com/a.png" })).toBeNull();
    expect(readSketch({ sketch: "data:image/svg+xml;base64,abc" })).toBeNull();
    expect(
      readSketch({
        sketch: "data:image/png;base64,abc) url(https://example.com",
      }),
    ).toBeNull();
    expect(readSketch({})).toBeNull();
  });
});

describe("message draft validation", () => {
  it("requires a title for every kind", () => {
    expect(validateMessageDraft(draft({ title: "  ", body: "Oi" }))).toContain(
      "Dê um título para a mensagem.",
    );
  });

  it("requires a body for letters, gratitude and conditional messages", () => {
    expect(
      validateMessageDraft(draft({ kind: "letter", body: "   " })),
    ).toContain("Escreva a mensagem antes de enviar.");
    expect(validateMessageDraft(draft({ kind: "thanks", body: "" }))).toContain(
      "Escreva a mensagem antes de enviar.",
    );
    expect(
      validateMessageDraft(
        draft({ kind: "conditional", body: "", memberId: "a" }),
      ),
    ).toContain("Escreva a mensagem antes de enviar.");
  });

  it("requires a recipient for conditional messages", () => {
    expect(
      validateMessageDraft(
        draft({ kind: "conditional", title: "Oi", body: "Quando voltar" }),
      ),
    ).toContain("Escolha quem recebe a mensagem condicional.");
  });

  it("requires at least two distinct poll options", () => {
    expect(
      validateMessageDraft(
        draft({ kind: "poll", title: "Almoço", pollOptions: "Sopa" }),
      ),
    ).toContain("Uma enquete precisa de pelo menos duas opções.");
    expect(
      validateMessageDraft(
        draft({ kind: "poll", title: "Almoço", pollOptions: "Sopa\nsopa" }),
      ),
    ).toContain("Uma enquete precisa de pelo menos duas opções.");
  });

  it("rejects invalid symbolic dates", () => {
    expect(
      validateMessageDraft(
        draft({ title: "Oi", body: "Tudo bem", date: "2026-02-30" }),
      ),
    ).toContain("Use uma data válida (AAAA-MM-DD).");
  });

  it("accepts a complete letter", () => {
    expect(
      validateMessageDraft(
        draft({ title: "Oi", body: "Tudo bem", date: "2026-03-12" }),
      ),
    ).toEqual([]);
  });
});

describe("buildMessageInput", () => {
  it("builds an anonymous poll payload", () => {
    const input = buildMessageInput(
      draft({
        kind: "poll",
        title: "  Almoço?  ",
        body: "",
        pollOptions: "Massa\nSopa",
        date: "2026-03-12",
      }),
    );

    expect(input.kind).toBe("poll");
    expect(input.title).toBe("Almoço?");
    expect(input.body).toBe("");
    expect(input.memberId).toBeNull();
    expect(input.date).toBe("2026-03-12");
    expect(input.extra?.options).toEqual(["Massa", "Sopa"]);
    expect(input.extra?.votes).toEqual({});
    expect(input.extra?.anonymous).toBe(true);
  });

  it("keeps board sketches and pin state", () => {
    const input = buildMessageInput(
      draft({
        kind: "board",
        title: "Mural",
        body: "Recado",
        sketch: "data:image/png;base64,abc",
        pinned: true,
      }),
    );

    expect(input.extra?.pinned).toBe(true);
    expect(input.extra?.sketch).toBe("data:image/png;base64,abc");
  });

  it("marks conditional messages as delivered only when the recipient fronts", () => {
    const input = buildMessageInput(
      draft({
        kind: "conditional",
        title: "Quando você voltar",
        body: "Oi",
        memberId: "m1",
      }),
    );

    expect(input.memberId).toBe("m1");
    expect(input.extra?.deliverWhenFronting).toBe(true);
  });

  it("leaves simple letters with an empty extra", () => {
    const input = buildMessageInput(draft({ title: "Oi", body: "Tudo bem" }));
    expect(input.extra).toEqual({});
  });
});

describe("formatMessageDate", () => {
  it("uses the shared short date format", () => {
    expect(formatMessageDate("2026-03-12")).toBe("12 mar");
    expect(formatMessageDate(null)).toBeNull();
  });
});

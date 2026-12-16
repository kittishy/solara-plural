import { describe, expect, it } from "vitest";
import type { RecordItem } from "../types";
import {
  adjustQuantity,
  buildOrganizeInput,
  emptyOrganizeDraft,
  groupAgenda,
  groupInventory,
  groupTasks,
  isOrganizeItem,
  isOverdue,
  isWishDone,
  moveTaskStatus,
  nextBookStatus,
  nextTaskStatus,
  readBookStatus,
  readLocation,
  readQuantity,
  readSafeUrl,
  readTaskStatus,
  readUrl,
  readWishPriority,
  sortAgenda,
  sortDiary,
  sortWishes,
  taskStatusLabel,
  toggleWishDone,
  validateOrganizeDraft,
  type OrganizeDraft,
} from "../organize-helpers";

const base: RecordItem = {
  id: "base",
  kind: "event",
  title: "Evento",
  body: "",
  memberId: null,
  date: null,
  extra: {},
  createdAt: "2026-03-01T10:00:00.000Z",
  updatedAt: "2026-03-01T10:00:00.000Z",
};

function make(overrides: Partial<RecordItem> = {}): RecordItem {
  return { ...base, ...overrides, extra: overrides.extra ?? {} };
}

function draft(kind: Parameters<typeof emptyOrganizeDraft>[0], overrides: Partial<OrganizeDraft> = {}) {
  return { ...emptyOrganizeDraft(kind, "2026-03-12"), ...overrides };
}

describe("organize kinds", () => {
  it("recognizes organize records and ignores mailbox records", () => {
    expect(isOrganizeItem(make({ kind: "event" }))).toBe(true);
    expect(isOrganizeItem(make({ kind: "diary" }))).toBe(true);
    expect(isOrganizeItem(make({ kind: "letter" }))).toBe(false);
  });
});

describe("agenda", () => {
  it("sorts by date, then time, and keeps undated items last", () => {
    const later = make({ id: "later", date: "2026-03-15", extra: { time: "09:00" } });
    const sooner = make({ id: "sooner", date: "2026-03-12", extra: { time: "18:00" } });
    const morning = make({ id: "morning", date: "2026-03-12", extra: { time: "08:30" } });
    const undated = make({ id: "undated", date: null });

    expect(sortAgenda([later, undated, sooner, morning]).map((item) => item.id)).toEqual([
      "morning",
      "sooner",
      "later",
      "undated",
    ]);
  });

  it("groups agenda items under friendly day labels", () => {
    const today = make({ id: "today", date: "2026-03-12" });
    const tomorrow = make({ id: "tomorrow", date: "2026-03-13" });
    const undated = make({ id: "undated", date: null });

    const groups = groupAgenda([tomorrow, undated, today], "2026-03-12");
    expect(groups.map((group) => group.label)).toEqual(["Hoje", "Amanhã", "Sem data"]);
    expect(groups[0].items.map((item) => item.id)).toEqual(["today"]);
  });

  it("flags dates before today as overdue", () => {
    expect(isOverdue("2026-03-11", "2026-03-12")).toBe(true);
    expect(isOverdue("2026-03-12", "2026-03-12")).toBe(false);
    expect(isOverdue(null, "2026-03-12")).toBe(false);
  });
});

describe("tasks", () => {
  it("reads a safe status and falls back to todo", () => {
    expect(readTaskStatus(make({ kind: "task", extra: { status: "doing" } }))).toBe("doing");
    expect(readTaskStatus(make({ kind: "task", extra: { status: "later" } }))).toBe("todo");
    expect(readTaskStatus(make({ kind: "task" }))).toBe("todo");
  });

  it("groups tasks in kanban order with newest updates first", () => {
    const todoOld = make({
      id: "todo-old",
      kind: "task",
      updatedAt: "2026-03-01T00:00:00.000Z",
    });
    const todoNew = make({
      id: "todo-new",
      kind: "task",
      updatedAt: "2026-03-05T00:00:00.000Z",
    });
    const doing = make({ id: "doing", kind: "task", extra: { status: "doing" } });
    const done = make({ id: "done", kind: "task", extra: { status: "done" } });

    const grouped = groupTasks([todoOld, doing, todoNew, done]);
    expect(grouped.todo.map((item) => item.id)).toEqual(["todo-new", "todo-old"]);
    expect(grouped.doing.map((item) => item.id)).toEqual(["doing"]);
    expect(grouped.done.map((item) => item.id)).toEqual(["done"]);
  });

  it("moves tasks across columns without falling off the edges", () => {
    expect(moveTaskStatus("todo", 1)).toBe("doing");
    expect(moveTaskStatus("doing", 1)).toBe("done");
    expect(moveTaskStatus("done", 1)).toBeNull();
    expect(moveTaskStatus("todo", -1)).toBeNull();
    expect(nextTaskStatus("todo")).toBe("doing");
    expect(nextTaskStatus("done")).toBe("todo");
    expect(taskStatusLabel("doing")).toBe("Fazendo");
  });
});

describe("inventory", () => {
  it("groups by location with unsorted items last and alphabetizes groups", () => {
    const kitchen = make({ id: "kitchen", kind: "inventory", title: "Arroz", extra: { location: "Cozinha" } });
    const room = make({ id: "room", kind: "inventory", title: "Caneta", extra: { location: "Quarto" } });
    const nowhere = make({ id: "nowhere", kind: "inventory", title: "Chave", extra: {} });

    const groups = groupInventory([room, nowhere, kitchen]);
    expect(groups.map((group) => group.location)).toEqual(["Cozinha", "Quarto", "Sem local"]);
    expect(groups[0].items.map((item) => item.id)).toEqual(["kitchen"]);
  });

  it("reads and adjusts quantities without mutating the extra", () => {
    expect(readQuantity({ quantity: 3 })).toBe(3);
    expect(readQuantity({ quantity: 2.9 })).toBe(2);
    expect(readQuantity({ quantity: -4 })).toBe(1);
    expect(readQuantity({})).toBe(1);

    const original = { quantity: 1, location: "Cozinha" };
    const next = adjustQuantity(original, 2);
    expect(readQuantity(next)).toBe(3);
    expect(next.location).toBe("Cozinha");
    expect(readQuantity(original)).toBe(1);
    expect(readQuantity(adjustQuantity({ quantity: 1 }, -5))).toBe(0);
  });

  it("reads a trimmed location", () => {
    expect(readLocation({ location: "  Armário  " })).toBe("Armário");
    expect(readLocation({})).toBe("");
  });
});

describe("library", () => {
  it("cycles book statuses", () => {
    expect(readBookStatus({ status: "lendo" })).toBe("lendo");
    expect(readBookStatus({ status: "perdido" })).toBe("quero");
    expect(nextBookStatus("quero")).toBe("lendo");
    expect(nextBookStatus("lendo")).toBe("lido");
    expect(nextBookStatus("lido")).toBe("quero");
  });
});

describe("wish list", () => {
  it("reads priority, done state and toggles without mutation", () => {
    expect(readWishPriority({ priority: "alta" })).toBe("alta");
    expect(readWishPriority({ priority: "urgente" })).toBe("media");
    expect(isWishDone({ done: true })).toBe(true);
    expect(isWishDone({})).toBe(false);

    const original = { priority: "alta", done: false };
    const next = toggleWishDone(original);
    expect(isWishDone(next)).toBe(true);
    expect(isWishDone(original)).toBe(false);
  });

  it("sorts undone wishes by priority and leaves done ones last", () => {
    const low = make({ id: "low", kind: "wish", extra: { priority: "baixa" } });
    const high = make({ id: "high", kind: "wish", extra: { priority: "alta" } });
    const done = make({ id: "done", kind: "wish", extra: { priority: "alta", done: true } });

    expect(sortWishes([done, low, high]).map((item) => item.id)).toEqual(["high", "low", "done"]);
  });
});

describe("diary", () => {
  it("sorts newest entries first and keeps undated entries last", () => {
    const older = make({ id: "older", kind: "diary", date: "2026-03-10" });
    const newer = make({ id: "newer", kind: "diary", date: "2026-03-12" });
    const undated = make({ id: "undated", kind: "diary", date: null });

    expect(sortDiary([older, undated, newer]).map((item) => item.id)).toEqual([
      "newer",
      "older",
      "undated",
    ]);
  });
});

describe("safe URLs", () => {
  it("accepts only http and https links", () => {
    expect(readSafeUrl("https://example.com/path")).toBe("https://example.com/path");
    expect(readSafeUrl(" http://example.com ")).toBe("http://example.com/");
    expect(readSafeUrl("javascript:alert(1)")).toBeNull();
    expect(readSafeUrl("ftp://example.com")).toBeNull();
    expect(readSafeUrl("")).toBeNull();
    expect(readUrl({ url: "https://example.com" })).toBe("https://example.com/");
  });
});

describe("organize draft validation", () => {
  it("requires titles for everything except the diary", () => {
    expect(validateOrganizeDraft("event", draft("event", { title: "" }))).toContain(
      "Dê um nome para este item."
    );
    expect(validateOrganizeDraft("task", draft("task", { title: " " }))).toContain(
      "Dê um nome para este item."
    );
    expect(validateOrganizeDraft("diary", draft("diary", { body: "Hoje foi bom" }))).toEqual([]);
  });

  it("requires an event date and a valid time", () => {
    expect(validateOrganizeDraft("event", draft("event", { title: "Consulta", date: "" }))).toContain(
      "Escolha uma data para o evento."
    );
    expect(
      validateOrganizeDraft("event", draft("event", { title: "Consulta", time: "25:00" }))
    ).toContain("Use um horário válido (HH:MM).");
  });

  it("requires an agreement body and an inventory location", () => {
    expect(validateOrganizeDraft("agreement", draft("agreement", { title: "Acordo", body: "" }))).toContain(
      "Escreva o combinado antes de salvar."
    );
    expect(
      validateOrganizeDraft("inventory", draft("inventory", { title: "Arroz", location: " " }))
    ).toContain("Informe onde o item fica guardado.");
  });

  it("rejects invalid inventory quantities and unsafe wish links", () => {
    expect(
      validateOrganizeDraft("inventory", draft("inventory", { title: "Arroz", location: "Cozinha", quantity: -1 }))
    ).toContain("A quantidade precisa ser um número inteiro maior ou igual a zero.");
    expect(
      validateOrganizeDraft("inventory", draft("inventory", { title: "Arroz", location: "Cozinha", quantity: 1.5 }))
    ).toContain("A quantidade precisa ser um número inteiro maior ou igual a zero.");
    expect(
      validateOrganizeDraft("wish", draft("wish", { title: "Fone", url: "javascript:alert(1)" }))
    ).toContain("Use um link http:// ou https://.");
  });

  it("requires a diary body and rejects impossible dates", () => {
    expect(validateOrganizeDraft("diary", draft("diary", { body: "   " }))).toContain(
      "Escreva no diário antes de salvar."
    );
    expect(
      validateOrganizeDraft("diary", draft("diary", { body: "Hoje", date: "2026-02-30" }))
    ).toContain("Use uma data válida (AAAA-MM-DD).");
  });

  it("accepts a complete event", () => {
    expect(
      validateOrganizeDraft(
        "event",
        draft("event", { title: "Consulta", date: "2026-03-12", time: "14:30" })
      )
    ).toEqual([]);
  });
});

describe("buildOrganizeInput", () => {
  it("builds an event with optional responsible and time", () => {
    const input = buildOrganizeInput(
      "event",
      draft("event", {
        title: "  Consulta  ",
        body: "Levar exames",
        memberId: "m1",
        date: "2026-03-12",
        time: "14:30",
      })
    );

    expect(input.kind).toBe("event");
    expect(input.title).toBe("Consulta");
    expect(input.body).toBe("Levar exames");
    expect(input.memberId).toBe("m1");
    expect(input.date).toBe("2026-03-12");
    expect(input.extra?.responsibleId).toBe("m1");
    expect(input.extra?.time).toBe("14:30");
  });

  it("builds a task with its kanban status", () => {
    const input = buildOrganizeInput("task", draft("task", { title: "Lavar louça", status: "doing" }));
    expect(input.extra?.status).toBe("doing");
    expect(input.memberId).toBeNull();
  });

  it("builds an agreement with a review date", () => {
    const input = buildOrganizeInput(
      "agreement",
      draft("agreement", { title: "Noites", body: "Avisar antes de dormir", date: "2026-04-01" })
    );
    expect(input.body).toBe("Avisar antes de dormir");
    expect(input.date).toBe("2026-04-01");
    expect(input.extra).toEqual({});
  });

  it("builds inventory with location, whole quantity and unit", () => {
    const input = buildOrganizeInput(
      "inventory",
      draft("inventory", {
        title: "Arroz",
        location: "  Armário  ",
        quantity: 3.7,
        unit: "pacotes",
        body: "Integral",
      })
    );
    expect(input.extra?.location).toBe("Armário");
    expect(input.extra?.quantity).toBe(3);
    expect(input.extra?.unit).toBe("pacotes");
  });

  it("builds a safe wish", () => {
    const input = buildOrganizeInput(
      "wish",
      draft("wish", {
        title: "Fone",
        url: "https://example.com/fone",
        priority: "alta",
        body: "Para ouvir música",
      })
    );
    expect(input.extra?.url).toBe("https://example.com/fone");
    expect(input.extra?.priority).toBe("alta");
    expect(input.extra?.done).toBe(false);
  });

  it("builds a library entry", () => {
    const input = buildOrganizeInput(
      "library",
      draft("library", {
        title: "A mão esquerda da escuridão",
        author: "Ursula K. Le Guin",
        bookStatus: "lendo",
      })
    );
    expect(input.extra?.author).toBe("Ursula K. Le Guin");
    expect(input.extra?.status).toBe("lendo");
  });

  it("builds a diary entry with an automatic title", () => {
    const input = buildOrganizeInput(
      "diary",
      draft("diary", { title: "", body: "Dia tranquilo", memberId: "m2", date: "2026-03-12" })
    );
    expect(input.title).toBe("Diário de 12 mar");
    expect(input.memberId).toBe("m2");
    expect(input.date).toBe("2026-03-12");
  });
});

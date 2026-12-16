import { describe, expect, it, vi } from "vitest";

const lookup = vi.hoisted(() => vi.fn());
vi.mock("@/lib/db", () => ({ db: { query: { continuityRecords: { findFirst: lookup } } } }));
import { deliveryContent, readNeutralPush } from "../push-privacy";

const detailed = {
  notificationId: "front:origin:recipient",
  title: "Ari",
  body: "Ari está na frente.",
  url: "/systems/origin",
};

describe("neutral push", () => {
  it("keeps existing content when no preference exists or when disabled", async () => {
    lookup.mockResolvedValueOnce(undefined).mockResolvedValueOnce({ extra: '{"neutral":false}' });
    expect(await deliveryContent("recipient", detailed)).toEqual(detailed);
    expect(await deliveryContent("recipient", detailed)).toEqual(detailed);
  });
  it("sends a neutral, stable collapse tag without the participant IDs, URL or message", async () => {
    lookup.mockResolvedValue({ extra: '{"neutral":true}' });
    const first = await deliveryContent("recipient", detailed);
    expect(first).toEqual(await deliveryContent("recipient", detailed));
    expect(first.notificationId).toMatch(/^front:[\w-]+$/);
    expect(first.url).toBe("/notifications");
    expect(JSON.stringify(first)).not.toMatch(/Ari|origin|recipient/);
    expect(detailed.title).toBe("Ari");
  });
  it("fails closed on malformed data or database errors without silently changing settings", async () => {
    lookup.mockResolvedValueOnce({ extra: "{}" }).mockRejectedValueOnce(new Error("connection"));
    expect((await deliveryContent("recipient", detailed)).title).toBe("Solara");
    expect((await deliveryContent("recipient", detailed)).title).toBe("Solara");
    lookup.mockRejectedValueOnce(new Error("connection"));
    await expect(readNeutralPush("recipient")).rejects.toThrow("connection");
  });
});

it.each([
  ["en", "You have a new update."],
  ["es", "Tienes una nueva actualización."],
  ["pt-BR", "Você tem uma nova atualização."],
  [undefined, "Você tem uma nova atualização."],
])("uses the recipient’s saved locale for a generic alert (%s)", async (language, expected) => {
  lookup.mockResolvedValueOnce({ extra: JSON.stringify({ neutral: true, language }) });
  const result = await deliveryContent("recipient", detailed);
  expect(result.body).toBe(expected);
  expect(JSON.stringify(result)).not.toMatch(/Ari|origin|recipient/);
});

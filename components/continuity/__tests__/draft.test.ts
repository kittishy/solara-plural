import { afterEach, describe, expect, it, vi } from "vitest";
import { syncDraft } from "../draft";

const draft = { id: "e181489a-a95a-4b32-99a7-cba6a4b76552", systemId: "a", body: "privado", date: "2026-12-16" };
afterEach(() => vi.restoreAllMocks());
describe("draft retry", () => {
  it("does not transmit text after an account change", async () => {
    const request = vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json({user:{id:"b"}}));
    await expect(syncDraft(draft)).resolves.toBe("account");
    expect(request).toHaveBeenCalledTimes(1);
    expect(JSON.stringify(request.mock.calls)).not.toContain("privado");
  });
  it("reuses the same ID after a lost confirmation", async () => {
    const request = vi.spyOn(globalThis,"fetch")
      .mockResolvedValueOnce(Response.json({user:{id:"a"}}))
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce(Response.json({user:{id:"a"}}))
      .mockResolvedValueOnce(Response.json({success:true}));
    await expect(syncDraft(draft)).resolves.toBe("retry");
    await expect(syncDraft(draft)).resolves.toBe("saved");
    expect(request.mock.calls[1][1]?.body).toBe(JSON.stringify(draft));
    expect(request.mock.calls[3][1]?.body).toBe(JSON.stringify(draft));
  });
});

import { describe, expect, it, vi } from "vitest";
import { daySources, saveRecord } from "../ContinuityLogic";

describe("continuity sources", () => {
  it("does not expose private notes or notes with previews disabled", () => {
    const notes = [
      { id:"one", title:"Aberta", isPrivate:0, updatedAt:"2026-01-03T12:00:00Z" },
      { id:"two", title:"Privada", isPrivate:1, updatedAt:"2026-01-03T13:00:00Z" },
    ];
    expect(daySources(notes, [], [], true)).toEqual([]);
    expect(daySources(notes, [], [], false).map(item => item.title)).toEqual(["Aberta"]);
  });

  it("resolves the names of members from prior fronts", () => {
    const rows = daySources([], [{id:"x",memberIds:["a"],startedAt:"2026-01-03T11:00:00Z"}], [{id:"a", name:"Luz"}], false);
    expect(rows[0]?.title).toContain("Luz");
  });

  it("requires a successful API envelope, leaves the record untouched on errors", async () => {
    const request = vi.spyOn(globalThis,"fetch").mockResolvedValueOnce(Response.json({user:{id:"a"}})).mockResolvedValueOnce(Response.json({success:false}));
    try {
      await expect(saveRecord("a", "PATCH",{id:"x",title:"Mural"})).rejects.toThrow();
      expect(request).toHaveBeenCalledWith("/api/continuity",expect.objectContaining({method:"PATCH",body:JSON.stringify({id:"x",title:"Mural"})}));
    } finally { request.mockRestore(); }
  });
});

it("does not transmit a message after switching accounts", async () => {
  const request = vi.spyOn(globalThis,"fetch").mockResolvedValueOnce(Response.json({user:{id:"b"}}));
  try {
    await expect(saveRecord("a", "POST",{kind:"letter",title:"Privado"})).rejects.toThrow();
    expect(request).toHaveBeenCalledTimes(1);
    expect(JSON.stringify(request.mock.calls)).not.toContain("Privado");
  } finally { request.mockRestore(); }
});

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { it, expect, vi } from "vitest";
import { FriendRow } from "../FriendRow";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
vi.mock("next/navigation", () => ({
  useRouter: () => ({}),
  usePathname: () => "/",
}));
const friend = {
  id: "ally",
  name: "Rose",
  accountType: "system",
  sharedMembers: [
    { id: "s", name: "Leaf" },
    { id: "m", name: "Sunny" },
    { id: "x", name: "Hidden", expiresAt: "2000-01-01T00:00:00Z" },
  ],
  currentFront: {
    members: [
      { id: "s", name: "Leaf" },
      { id: "x", name: "Hidden" },
    ],
  },
};
function render(canShare: boolean, person = friend) {
  const props = {
    initialLanguage: "en",
    children: createElement(FriendRow, {
      friend: person,
      canShare,
      onRemove: vi.fn(),
      onShare: vi.fn(),
    }),
  } as const;
  return renderToStaticMarkup(createElement(LanguageProvider, props));
}
it("links to approved profiles from the friends list and removes expired names", () => {
  const html = render(true);
  for (const id of ["s", "m"])
    expect(html).toContain("/systems/ally#member-" + id);
  expect(html).not.toContain("Hidden");
});
it("never shows former members for a singlet, or sharing controls for a singlet viewer", () => {
  const html = render(false, { ...friend, accountType: "singlet" });
  expect(html).not.toContain("#member-");
  expect(html).not.toContain("Leaf");
  expect(html).not.toContain("Sunny");
  expect(html).not.toContain("Sharing settings");
});

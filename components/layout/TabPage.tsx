"use client";

import { useLayoutEffect, useRef, type ComponentPropsWithoutRef } from "react";

// Only hand off a frame within one commit under the same dashboard.
// Logout and hard reloads must never inherit a previous screen.
const frames = new WeakMap<HTMLElement, { page: HTMLElement; rect: DOMRect }>();

export function TabPage({ busy = false, ...props }: ComponentPropsWithoutRef<"div"> & { busy?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const outgoing = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    const page = ref.current!;
    const main = page.closest("main");
    if (!main) return;
    const motion = window.matchMedia("(prefers-reduced-motion: no-preference)");
    const previous = frames.get(main);
    frames.delete(main);

    function clear() {
      outgoing.current?.remove();
      outgoing.current = null;
      page.style.removeProperty("visibility");
    }

    if (previous && previous.page !== page && !previous.page.isConnected && motion.matches) {
      const { rect } = previous;
      // Reuse the detached DOM. Cloning it would request uncached avatars again.
      const snapshot = previous.page;
      snapshot.inert = true;
      snapshot.setAttribute("aria-hidden", "true");
      snapshot.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
      snapshot.classList.add("solara-outgoing");
      Object.assign(snapshot.style, {
        top: rect.top + "px", left: rect.left + "px", width: rect.width + "px",
      });
      main.append(snapshot);
      outgoing.current = snapshot;
    }

    // A stalled request must eventually expose the destination's own retry UI.
    const timeout = outgoing.current ? window.setTimeout(clear, 15_000) : undefined;
    motion.addEventListener?.("change", clear);
    return () => {
      window.clearTimeout(timeout);
      motion.removeEventListener?.("change", clear);
      const visible = outgoing.current ?? page;
      if (motion.matches && visible.isConnected) {
        frames.set(main, { page: visible, rect: visible.getBoundingClientRect() });
        queueMicrotask(() => frames.delete(main));
      }
      clear();
    };
  }, []);

  useLayoutEffect(() => {
    const page = ref.current!;
    const snapshot = outgoing.current;
    if (!snapshot) return;
    if (busy) {
      page.style.visibility = "hidden";
      return;
    }

    page.style.removeProperty("visibility");
    if (!page.animate) {
      snapshot.remove();
      outgoing.current = null;
      return;
    }
    const timing = { duration: 260, easing: "ease-in-out" };
    const enter = page.animate([{ opacity: 0 }, { opacity: 1 }], timing);
    const fade = snapshot.animate([{ opacity: 1 }, { opacity: 0 }], timing);
    fade.onfinish = () => {
      snapshot.remove();
      if (outgoing.current === snapshot) outgoing.current = null;
    };
    return () => {
      enter.cancel();
      fade.cancel();
    };
  }, [busy]);

  return <div ref={ref} {...props} />;
}

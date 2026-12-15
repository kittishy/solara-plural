"use client";

import { useLayoutEffect, useRef, type ComponentPropsWithoutRef } from "react";

// Hand off the outgoing frame only within the same React commit. A detail
// page, logout or hard reload must never inherit a previous tab.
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

    if (previous && previous.page !== page && motion.matches) {
      const { rect } = previous;
      // Never mount a second React tree or repeat its data requests.
      const copy = previous.page.cloneNode(true) as HTMLElement;
      copy.inert = true;
      copy.setAttribute("aria-hidden", "true");
      copy.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
      copy.classList.add("solara-outgoing");
      Object.assign(copy.style, {
        top: rect.top + "px", left: rect.left + "px", width: rect.width + "px",
      });
      main.append(copy);
      outgoing.current = copy;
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
    const copy = outgoing.current;
    if (!copy) return;
    if (busy) {
      page.style.visibility = "hidden";
      return;
    }

    page.style.removeProperty("visibility");
    if (!page.animate) {
      copy.remove();
      outgoing.current = null;
      return;
    }
    const timing = { duration: 260, easing: "ease-in-out" };
    const enter = page.animate([{ opacity: 0 }, { opacity: 1 }], timing);
    const fade = copy.animate([{ opacity: 1 }, { opacity: 0 }], timing);
    fade.onfinish = () => {
      copy.remove();
      if (outgoing.current === copy) outgoing.current = null;
    };
    return () => {
      enter.cancel();
      fade.cancel();
    };
  }, [busy]);

  return <div ref={ref} {...props} />;
}

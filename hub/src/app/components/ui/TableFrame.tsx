"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";

/**
 * The frame around a table. A table wider than a phone scrolls sideways
 * inside it, and the edge it runs under fades out while there is more that
 * way, so the hidden columns are not a secret. The scroller is `relative`
 * so that `sr-only` text in the table (absolutely positioned) stays inside it.
 */
export function TableFrame({ children }: { children: ReactNode }) {
  const scroller = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState({ left: false, right: false });

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => {
      const left = el.scrollLeft > 1;
      const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
      setMore((was) => (was.left === left && was.right === right ? was : { left, right }));
    };
    measure();
    el.addEventListener("scroll", measure, { passive: true });
    const resize = new ResizeObserver(measure);
    resize.observe(el);
    if (el.firstElementChild) resize.observe(el.firstElementChild);
    return () => {
      el.removeEventListener("scroll", measure);
      resize.disconnect();
    };
  }, []);

  const fade = "pointer-events-none absolute inset-y-0 z-10 w-7 from-background/90 to-transparent transition-opacity duration-200";
  return (
    <div className="relative overflow-hidden rounded-xl border border-border bg-surface">
      <div ref={scroller} className="relative overflow-x-auto">
        {children}
      </div>
      <div aria-hidden="true" className={`${fade} left-0 bg-gradient-to-r ${more.left ? "opacity-100" : "opacity-0"}`} />
      <div aria-hidden="true" className={`${fade} right-0 bg-gradient-to-l ${more.right ? "opacity-100" : "opacity-0"}`} />
    </div>
  );
}

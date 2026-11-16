import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { CONTACT } from "../content";

const button =
  "inline-flex h-11 items-center justify-center gap-2.5 rounded-lg px-5 text-[15px] font-medium whitespace-nowrap transition-colors select-none";

export const primary = `${button} bg-grape text-paper hover:bg-ink`;
export const secondary = `${button} border border-ink/25 text-ink hover:border-ink hover:bg-ink/5`;

/** An underlined link in running text. */
export const textLink = "underline decoration-rule decoration-2 underline-offset-4 transition-colors hover:decoration-grape";

/** The small label that stands where a download button will. */
export function Soon({ onGrape = false }: { onGrape?: boolean }) {
  return (
    <span
      className={`rounded px-1.5 py-0.5 text-[11px] font-medium tracking-wider uppercase ${onGrape ? "bg-paper/20 text-paper" : "bg-amber/25 text-amber-ink"}`}
    >
      Coming soon
    </span>
  );
}

/** The main button, everywhere: to the Get Rtveli page. */
export function GetRtveli({ tag = false, className = "" }: { tag?: boolean; className?: string }) {
  return (
    <Link to="/get" className={`${primary} ${className}`}>
      Get Rtveli
      {tag && <Soon onGrape />}
    </Link>
  );
}

/** Shown only once content.ts has somewhere for it to lead. */
export function Contact({ className = "" }: { className?: string }) {
  if (!CONTACT) return null;
  return (
    <a href={CONTACT} className={`${secondary} ${className}`}>
      Contact
    </a>
  );
}

export function Section({ id, children, className = "" }: { id?: string; children: ReactNode; className?: string }) {
  return (
    <section id={id} className={`mx-auto w-full max-w-6xl px-5 sm:px-8 ${className}`}>
      {children}
    </section>
  );
}

/** A section's small label above its heading: a leaf-green word between hairlines. */
export function Kicker({ children }: { children: ReactNode }) {
  return <p className="font-mono text-xs tracking-[0.18em] text-leaf uppercase">{children}</p>;
}

export function Logo({ size = 28 }: { size?: number }) {
  return <img src="/logo.svg" width={size} height={size} alt="" className="inline-block" />;
}

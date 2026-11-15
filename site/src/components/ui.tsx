import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { Mail } from "lucide-react";
import { CONTACT, type Tone } from "../content";

const pill =
  "inline-flex h-11 items-center justify-center gap-2 rounded-full px-5 text-sm font-medium whitespace-nowrap transition-colors select-none";

export const primary = `${pill} bg-ink text-dark hover:bg-white`;
export const secondary = `${pill} border border-white/10 bg-white/[0.07] text-ink hover:bg-white/[0.12]`;

/** The small label that stands where a download button will. */
export function Soon({ dark = false }: { dark?: boolean }) {
  return (
    <span
      className={`rounded-full px-2 py-0.5 text-[11px] font-medium tracking-wide uppercase ${dark ? "bg-dark/15 text-dark" : "bg-white/10 text-muted"}`}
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
      {tag && <Soon dark />}
    </Link>
  );
}

/** Shown only once content.ts has somewhere for it to lead. */
export function Contact({ className = "" }: { className?: string }) {
  if (!CONTACT) return null;
  return (
    <a href={CONTACT} className={`${secondary} ${className}`}>
      <Mail size={16} aria-hidden="true" />
      Contact
    </a>
  );
}

/** The fills of the colour cards, and the dark words on them. */
export const TONES: Record<Tone, string> = {
  lilac: "bg-on-lilac text-dark",
  amber: "bg-on-amber text-dark",
  leaf: "bg-on-leaf text-dark",
  sky: "bg-on-sky text-dark",
};

export function Section({ id, children, className = "" }: { id?: string; children: ReactNode; className?: string }) {
  return (
    <section id={id} className={`mx-auto w-full max-w-6xl px-4 sm:px-6 ${className}`}>
      {children}
    </section>
  );
}

export function Logo({ size = 28 }: { size?: number }) {
  return <img src="/logo.svg" width={size} height={size} alt="" className="inline-block" />;
}

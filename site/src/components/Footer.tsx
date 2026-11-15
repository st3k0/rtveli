import { Link } from "@tanstack/react-router";
import { CONTACT, PROVIDERS, SECTIONS, TAGLINE } from "../content";
import { Logo } from "./ui";

export function Footer() {
  return (
    <footer className="border-t border-line">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-16 sm:px-6 md:grid-cols-[1.4fr_1fr_1fr]">
        <div>
          <Link to="/" className="flex items-center gap-2.5 text-[15px] font-semibold">
            <Logo />
            Rtveli
          </Link>
          <p className="mt-6 max-w-sm text-2xl leading-snug font-medium tracking-tight">{TAGLINE}</p>
        </div>

        <nav aria-label="Rtveli">
          <h2 className="font-mono text-xs tracking-widest text-faint uppercase">Rtveli</h2>
          <ul className="mt-4 space-y-3 text-sm text-muted">
            {SECTIONS.map(({ label, hash }) => (
              <li key={hash}>
                <Link to="/" hash={hash} className="hover:text-ink">
                  {label}
                </Link>
              </li>
            ))}
            <li>
              <Link to="/get" className="hover:text-ink">
                Get Rtveli
              </Link>
            </li>
            {CONTACT && (
              <li>
                <a href={CONTACT} className="hover:text-ink">
                  Contact
                </a>
              </li>
            )}
          </ul>
        </nav>

        <div>
          <h2 className="font-mono text-xs tracking-widest text-faint uppercase">Works with</h2>
          <ul className="mt-4 grid grid-cols-2 gap-x-6 gap-y-3 text-sm text-muted">
            {PROVIDERS.map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </div>
      </div>

      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 px-4 pb-10 text-xs text-faint sm:px-6">
        <span>© 2026 Rtveli</span>
        <span className="flex items-center gap-2">
          <span className="size-1.5 rounded-full bg-amber" aria-hidden="true" />
          Coming soon for Mac, iPhone and iPad
        </span>
      </div>
    </footer>
  );
}

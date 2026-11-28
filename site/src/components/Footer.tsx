import { Link } from "@tanstack/react-router";
import { CONTACT, NAME, PROVIDERS, SECTIONS, TAGLINE } from "../content";
import { Logo } from "./ui";

export function Footer() {
  return (
    <footer className="bg-ink text-paper">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-5 py-16 sm:px-8 md:grid-cols-[1.5fr_1fr_1fr]">
        <div>
          <Link to="/" className="display flex items-center gap-2.5 text-[22px]">
            <Logo size={30} />
            Rtveli
          </Link>
          <p className="display mt-6 max-w-sm text-3xl text-paper/90">{TAGLINE}</p>
          <p className="mt-5 text-sm text-paper/55">
            <span lang="ka">{NAME.georgian}</span> · {NAME.said} · {NAME.means}.
          </p>
        </div>

        <nav aria-label="Rtveli">
          <h2 className="font-mono text-xs tracking-[0.18em] text-paper/50 uppercase">On this site</h2>
          <ul className="mt-4 space-y-3 text-[15px] text-paper/80">
            {SECTIONS.map(({ label, hash }) => (
              <li key={hash}>
                <Link to="/" hash={hash} className="hover:text-paper">
                  {label}
                </Link>
              </li>
            ))}
            <li>
              <Link to="/get" className="hover:text-paper">
                Get Rtveli
              </Link>
            </li>
            {CONTACT && (
              <li>
                <a href={CONTACT} className="hover:text-paper">
                  Contact
                </a>
              </li>
            )}
          </ul>
        </nav>

        <div>
          <h2 className="font-mono text-xs tracking-[0.18em] text-paper/50 uppercase">Runs on</h2>
          <ul className="mt-4 space-y-3 text-[15px] text-paper/80">
            {PROVIDERS.map(({ name }) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </div>
      </div>

      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 border-t border-paper/15 px-5 py-6 text-xs text-paper/50 sm:px-8">
        <span>© 2026 Rtveli</span>
        <span>For Mac now; for iPhone and iPad soon</span>
      </div>
    </footer>
  );
}

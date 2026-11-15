import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { Dialog } from "@base-ui/react/dialog";
import { Menu, X } from "lucide-react";
import { SECTIONS } from "../content";
import { Contact, GetRtveli, Logo } from "./ui";

export function Header() {
  const [open, setOpen] = useState(false);
  return (
    <header className="fixed inset-x-0 top-0 z-40">
      {/* What scrolls underneath blurs and dims, fading out below the bar. */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-28 bg-gradient-to-b from-page via-page/90 to-page/0 backdrop-blur-md [mask-image:linear-gradient(black_60%,transparent)]"
      />
      <div className="mx-auto flex max-w-6xl items-center justify-between gap-4 px-4 py-4 sm:px-6">
        <Link to="/" className="flex items-center gap-2.5 text-[15px] font-semibold">
          <Logo />
          Rtveli
        </Link>

        <nav
          aria-label="Sections"
          className="hidden items-center rounded-full border border-white/10 bg-card/80 p-1 text-sm text-muted backdrop-blur md:flex"
        >
          {SECTIONS.map(({ label, hash }) => (
            <Link key={hash} to="/" hash={hash} className="rounded-full px-4 py-1.5 transition-colors hover:text-ink">
              {label}
            </Link>
          ))}
        </nav>

        <div className="flex items-center gap-2">
          <GetRtveli className="!h-9 !px-4" />
          <Dialog.Root open={open} onOpenChange={setOpen}>
            <Dialog.Trigger
              aria-label="Menu"
              className="flex size-9 items-center justify-center rounded-full border border-white/10 bg-white/[0.07] md:hidden"
            >
              <Menu size={18} aria-hidden="true" />
            </Dialog.Trigger>
            <Dialog.Portal>
              <Dialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-black/60 transition-opacity duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0 supports-[-webkit-touch-callout:none]:absolute" />
              <Dialog.Popup className="fixed inset-x-3 top-3 z-50 rounded-card border border-line bg-card p-5 transition-[opacity,translate] duration-150 data-ending-style:-translate-y-2 data-ending-style:opacity-0 data-starting-style:-translate-y-2 data-starting-style:opacity-0">
                <div className="flex items-center justify-between">
                  <Dialog.Title className="flex items-center gap-2.5 text-[15px] font-semibold">
                    <Logo />
                    Rtveli
                  </Dialog.Title>
                  <Dialog.Close
                    aria-label="Close"
                    className="flex size-9 items-center justify-center rounded-full border border-white/10 bg-white/[0.07]"
                  >
                    <X size={18} aria-hidden="true" />
                  </Dialog.Close>
                </div>
                <nav aria-label="Sections" className="mt-4 flex flex-col text-lg">
                  {SECTIONS.map(({ label, hash }) => (
                    <Link
                      key={hash}
                      to="/"
                      hash={hash}
                      onClick={() => setOpen(false)}
                      className="border-b border-line py-3"
                    >
                      {label}
                    </Link>
                  ))}
                </nav>
                <div className="mt-5 flex flex-col gap-2" onClick={() => setOpen(false)}>
                  <GetRtveli tag />
                  <Contact />
                </div>
              </Dialog.Popup>
            </Dialog.Portal>
          </Dialog.Root>
        </div>
      </div>
    </header>
  );
}

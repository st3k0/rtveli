import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { Dialog } from "@base-ui/react/dialog";
import { Menu, X } from "lucide-react";
import { SECTIONS } from "../content";
import { Contact, GetRtveli, Logo } from "./ui";

export function Header() {
  const [open, setOpen] = useState(false);
  return (
    <header className="sticky top-0 z-40 border-b border-rule bg-paper/90 backdrop-blur">
      <div className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-6 px-5 sm:px-8">
        <Link to="/" className="display flex items-center gap-2.5 text-[22px]">
          <Logo size={30} />
          Rtveli
        </Link>

        <div className="flex items-center gap-7">
          <nav aria-label="Sections" className="hidden items-center gap-7 text-[15px] text-muted md:flex">
            {SECTIONS.map(({ label, hash }) => (
              <Link key={hash} to="/" hash={hash} className="transition-colors hover:text-ink">
                {label}
              </Link>
            ))}
          </nav>
          <div className="flex items-center gap-2">
            <GetRtveli className="!h-9 !px-4 !text-sm" />

            <Dialog.Root open={open} onOpenChange={setOpen}>
              <Dialog.Trigger aria-label="Menu" className="-mr-1.5 flex size-9 items-center justify-center rounded-lg md:hidden">
                <Menu size={22} aria-hidden="true" />
              </Dialog.Trigger>
              <Dialog.Portal>
                <Dialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-ink/40 transition-opacity duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0 supports-[-webkit-touch-callout:none]:absolute" />
                <Dialog.Popup className="fixed inset-x-0 top-0 z-50 border-b border-rule bg-paper px-5 pb-6 transition-[opacity,translate] duration-150 data-ending-style:-translate-y-2 data-ending-style:opacity-0 data-starting-style:-translate-y-2 data-starting-style:opacity-0">
                  <div className="flex h-16 items-center justify-between">
                    <Dialog.Title className="display flex items-center gap-2.5 text-[22px]">
                      <Logo size={30} />
                      Rtveli
                    </Dialog.Title>
                    <Dialog.Close aria-label="Close" className="-mr-1.5 flex size-9 items-center justify-center rounded-lg">
                      <X size={22} aria-hidden="true" />
                    </Dialog.Close>
                  </div>
                  <nav aria-label="Sections" className="display flex flex-col border-t border-rule text-2xl">
                    {SECTIONS.map(({ label, hash }) => (
                      <Link key={hash} to="/" hash={hash} onClick={() => setOpen(false)} className="border-b border-rule py-3.5">
                        {label}
                      </Link>
                    ))}
                  </nav>
                  <div className="mt-6 flex flex-col gap-2" onClick={() => setOpen(false)}>
                    <GetRtveli tag />
                    <Contact />
                  </div>
                </Dialog.Popup>
              </Dialog.Portal>
            </Dialog.Root>
          </div>
        </div>
      </div>
    </header>
  );
}

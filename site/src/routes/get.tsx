import { createFileRoute } from "@tanstack/react-router";
import { Laptop, Server, Smartphone, type LucideIcon } from "lucide-react";
import { PLATFORMS } from "../content";
import { RunsOn } from "../components/Sections";
import { Contact, Kicker, Section, Soon } from "../components/ui";

export const Route = createFileRoute("/get")({
  head: () => ({
    meta: [
      { title: "Get Rtveli" },
      {
        name: "description",
        content: "Rtveli isn't out yet. What it will come as, and what each needs: the desktop app for Mac, the app for iPhone and iPad, and the server for teams.",
      },
    ],
  }),
  component: Get,
});

const ICONS: Record<(typeof PLATFORMS)[number]["id"], LucideIcon> = { mac: Laptop, phone: Smartphone, server: Server };

function Get() {
  return (
    <main>
      <Section className="py-16 sm:py-24">
        <Kicker>Coming soon</Kicker>
        <h1 className="display mt-5 text-[clamp(2.75rem,6.6vw,5.5rem)]">Get Rtveli</h1>
        <p className="mt-7 max-w-xl text-lg leading-relaxed text-muted sm:text-xl">
          Rtveli isn't out yet, so there's nothing to download today. When it is, you'll get it here. This is what it
          will come as, and what each one needs.
        </p>
        <div className="mt-8 flex">
          <Contact />
        </div>

        <div className="mt-16 grid grid-cols-1 border-t border-ink md:grid-cols-3 md:divide-x md:divide-rule">
          {PLATFORMS.map(({ id, name, line, rows }) => {
            const Icon = ICONS[id];
            return (
              <article key={id} id={id} className="border-b border-rule py-9 md:px-8 md:first:pl-0 md:last:pr-0">
                <p className="flex items-center justify-between">
                  <Icon size={36} strokeWidth={1.4} className="text-grape" aria-hidden="true" />
                  <Soon />
                </p>
                <h2 className="display mt-7 text-4xl">{name}</h2>
                <p className="mt-3 text-[16px] leading-relaxed text-muted">{line}</p>
                <dl className="mt-7 text-[15px]">
                  {rows.map(([label, value]) => (
                    <div key={label} className="grid grid-cols-[4.5rem_1fr] gap-4 border-t border-rule py-3">
                      <dt className="text-muted">{label}</dt>
                      <dd>{value}</dd>
                    </div>
                  ))}
                </dl>
              </article>
            );
          })}
        </div>
      </Section>

      <RunsOn />
    </main>
  );
}

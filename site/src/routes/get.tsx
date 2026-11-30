import { createFileRoute } from "@tanstack/react-router";
import { Download, Laptop, Server, Smartphone, type LucideIcon } from "lucide-react";
import { DOWNLOAD, IMAGE, PLATFORMS, SELF_HOSTING, SOURCE } from "../content";
import { RunsOn } from "../components/Sections";
import { Contact, Kicker, Section, Soon, primary, secondary, textLink } from "../components/ui";

export const Route = createFileRoute("/get")({
  head: () => ({
    meta: [
      { title: "Get Rtveli" },
      {
        name: "description",
        content:
          "Download Rtveli for Mac, on Apple silicon or Intel, and it updates itself. Or run the server for your team, or build it from source. The app for iPhone and iPad is coming soon.",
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
        <Kicker>Download</Kicker>
        <h1 className="display mt-5 text-[clamp(2.75rem,6.6vw,5.5rem)]">Get Rtveli</h1>
        <p className="mt-7 max-w-xl text-lg leading-relaxed text-muted sm:text-xl">
          Download Rtveli.dmg, open it, and drag Rtveli to Applications. It runs on Macs with Apple silicon or Intel, on
          macOS 13 or later. After that it updates itself: a new version downloads in the background, and installs when
          you press Restart to update.
        </p>
        <div className="mt-8 flex flex-wrap gap-3">
          <a href={DOWNLOAD} className={primary}>
            <Download size={18} aria-hidden="true" />
            Download for Mac
          </a>
          <a href={SOURCE} className={secondary}>
            Build from source
          </a>
          <Contact />
        </div>
        <p className="mt-6 max-w-xl text-[15px] leading-relaxed text-muted">
          macOS blocks the first open for now, because the app isn't notarized yet: open it once, then press Open Anyway
          in System Settings → Privacy & Security.
        </p>
        <p className="mt-3 max-w-xl text-[15px] leading-relaxed text-muted">
          For a team, the server comes as an image, <code className="font-mono text-[14px] text-ink">{IMAGE}</code>:{" "}
          <a href={SELF_HOSTING} className={textLink}>
            how to run it
          </a>
          .
        </p>

        <div className="mt-16 grid grid-cols-1 border-t border-ink/40 md:grid-cols-3 md:divide-x md:divide-rule">
          {PLATFORMS.map(({ id, name, line, soon, rows }) => {
            const Icon = ICONS[id];
            return (
              <article key={id} id={id} className="border-b border-rule py-9 md:px-8 md:first:pl-0 md:last:pr-0">
                <p className="flex items-center justify-between">
                  <Icon size={36} strokeWidth={1.4} className="text-grape" aria-hidden="true" />
                  {soon && <Soon />}
                </p>
                <h2 className="display mt-7 text-4xl">{name}</h2>
                <p className="mt-3 text-[16px] leading-relaxed text-muted">{line}</p>
                <dl className="mt-7 text-[15px]">
                  {rows.map(([label, value]) => (
                    <div key={label} className="grid grid-cols-[4.5rem_1fr] gap-4 border-t border-rule py-3">
                      <dt className="text-muted">{label}</dt>
                      <dd className="break-words">{value}</dd>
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

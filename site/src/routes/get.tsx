import { createFileRoute } from "@tanstack/react-router";
import { PROVIDERS } from "../content";
import { Platforms } from "../components/Sections";
import { Contact, Section } from "../components/ui";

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

function Get() {
  return (
    <main>
      <Section className="pt-36 pb-12 text-center sm:pt-44">
        <p className="inline-flex rounded-full bg-ink px-3 py-1 text-xs font-medium text-dark">Coming soon</p>
        <h1 className="mt-6 text-[clamp(3rem,9vw,5.5rem)] leading-none font-medium tracking-[-0.04em]">Get Rtveli</h1>
        <p className="mx-auto mt-6 max-w-xl text-lg leading-relaxed text-muted">
          Rtveli isn't out yet, so there's nothing to download today. When it is, you'll get it here. This is what it
          will come as, and what each one needs.
        </p>
        <div className="mt-8 flex justify-center">
          <Contact />
        </div>
      </Section>

      <Section className="pb-20">
        <Platforms detailed />
      </Section>

      <Section className="pb-28">
        <div className="rounded-card border border-line bg-card p-7 sm:p-9">
          <h2 className="text-2xl font-medium tracking-tight">What your agents run on</h2>
          <p className="mt-2.5 max-w-2xl text-[15px] leading-relaxed text-muted">
            Rtveli doesn't sell AI. Each agent runs on a plan or a model of your own: sign in to one of these in a
            terminal as you usually do, or run Ollama for models on your own computer.
          </p>
          <ul className="mt-6 flex flex-wrap gap-2.5">
            {PROVIDERS.map((name) => (
              <li key={name} className="rounded-full border border-line bg-page px-4 py-2 text-sm">
                {name}
              </li>
            ))}
          </ul>
        </div>
      </Section>
    </main>
  );
}

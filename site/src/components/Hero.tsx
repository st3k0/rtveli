import { Tabs } from "@base-ui/react/tabs";
import { shot, type ShotName } from "../shots";
import { Contact, GetRtveli, Section } from "./ui";

export function Hero() {
  return (
    <div className="relative">
      {/* The logo's violet and amber, as light behind the headline. */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-[56rem]"
        style={{
          background:
            "radial-gradient(52% 46% at 50% 0%, rgb(124 77 219 / 0.42), transparent 72%), radial-gradient(26% 26% at 72% 34%, rgb(245 166 35 / 0.16), transparent 70%)",
        }}
      />

      <Section className="pt-36 pb-14 text-center sm:pt-44 sm:pb-20">
        <p className="inline-flex items-center gap-2.5 rounded-full border border-white/10 bg-white/[0.06] py-1 pr-4 pl-1 text-xs text-muted">
          <span className="rounded-full bg-ink px-2.5 py-0.5 font-medium text-dark">Coming soon</span>
          Mac · iPhone · iPad · Web
        </p>

        <h1 className="mt-8 flex flex-wrap items-center justify-center gap-x-[0.22em] text-[clamp(3.25rem,11vw,6.75rem)] leading-none font-medium tracking-[-0.04em]">
          Meet
          <span className="flex items-center gap-x-[0.12em]">
            <img src="/logo.svg" alt="" width={96} height={96} className="size-[0.9em]" />
            Rtveli
          </span>
        </h1>

        <p className="mx-auto mt-8 max-w-2xl text-lg leading-relaxed text-muted sm:text-xl">
          A team of AI agents that works together on your own computer. Run{" "}
          <strong className="font-medium text-ink">Claude Code</strong>, <strong className="font-medium text-ink">Codex</strong>,{" "}
          <strong className="font-medium text-ink">Gemini</strong> and your own models in one workspace, where agents hand work to each
          other and ask before they act.
        </p>

        <div className="mt-10 flex flex-wrap items-center justify-center gap-3">
          <GetRtveli tag />
          <Contact />
        </div>
      </Section>

      <Section>
        <AppWindow />
      </Section>
    </div>
  );
}

const SCREENS: { name: ShotName; label: string }[] = [
  { name: "team", label: "Team" },
  { name: "plan", label: "Plan" },
  { name: "steps", label: "Steps" },
  { name: "workflow", label: "Workflow" },
  { name: "usage", label: "Usage" },
];

/** The app itself, in a window: real screenshots, one per tab. */
function AppWindow() {
  return (
    <Tabs.Root defaultValue="team" className="relative">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-[8%] -top-8 -z-10 h-40 rounded-full bg-gradient-to-r from-grape via-lilac to-amber opacity-45 blur-3xl"
      />
      <div className="overflow-hidden rounded-2xl border border-white/10 bg-well shadow-2xl shadow-black/60">
        <div className="flex items-center gap-3 border-b border-white/[0.06] px-4 py-2.5">
          <span aria-hidden="true" className="hidden w-14 gap-1.5 sm:flex">
            <i className="size-2.5 rounded-full bg-white/15" />
            <i className="size-2.5 rounded-full bg-white/15" />
            <i className="size-2.5 rounded-full bg-white/15" />
          </span>
          <Tabs.List
            aria-label="Screens of the app"
            className="relative z-0 mx-auto flex max-w-full overflow-x-auto rounded-full bg-white/[0.05] p-0.5 text-[13px] sm:text-sm"
          >
            {SCREENS.map(({ name, label }) => (
              <Tabs.Tab
                key={name}
                value={name}
                className="rounded-full px-3 py-1 whitespace-nowrap text-muted transition-colors select-none hover:text-ink data-active:text-ink sm:px-4"
              >
                {label}
              </Tabs.Tab>
            ))}
            <Tabs.Indicator className="absolute top-0.5 left-0 -z-1 h-[calc(100%-4px)] w-(--active-tab-width) translate-x-(--active-tab-left) rounded-full bg-white/10 transition-[translate,width] duration-200 ease-out" />
          </Tabs.List>
          <span aria-hidden="true" className="hidden w-14 sm:block" />
        </div>

        <div className="aspect-[2480/1520]">
          {SCREENS.map(({ name }, index) => {
            const { src, alt, width, height } = shot(name);
            return (
              <Tabs.Panel key={name} value={name}>
                <img
                  src={src}
                  alt={alt}
                  width={width}
                  height={height}
                  loading={index === 0 ? "eager" : "lazy"}
                  fetchPriority={index === 0 ? "high" : "auto"}
                  className="block h-auto w-full"
                />
              </Tabs.Panel>
            );
          })}
        </div>
      </div>
    </Tabs.Root>
  );
}

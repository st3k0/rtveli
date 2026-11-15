import { createFileRoute } from "@tanstack/react-router";
import { Features } from "../components/Features";
import { Handoff } from "../components/Handoff";
import { Hero } from "../components/Hero";
import { Closing, GetSection, Price, Questions, Team } from "../components/Sections";

export const Route = createFileRoute("/")({ component: Home });

function Home() {
  return (
    <main>
      <Hero />
      <Handoff />
      <Features />
      <Price />
      <Team />
      <Questions />
      <GetSection />
      <Closing />
    </main>
  );
}

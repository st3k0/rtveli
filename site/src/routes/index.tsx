import { createFileRoute } from "@tanstack/react-router";
import { Hero } from "../components/Hero";
import { More } from "../components/More";
import { GetRows, Price, Questions, RunsOn, Team } from "../components/Sections";
import { Task } from "../components/Task";

export const Route = createFileRoute("/")({ component: Home });

function Home() {
  return (
    <main>
      <Hero />
      <Task />
      <More />
      <RunsOn />
      <Price />
      <Team />
      <Questions />
      <GetRows />
    </main>
  );
}

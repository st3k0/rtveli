import { createFileRoute } from "@tanstack/react-router";
import { NotFound } from "../components/NotFound";

// Any address that isn't a page. The build writes this out once, as 404.html (vite.config.ts),
// which static hosts serve for an address that doesn't exist; in the browser the same route
// matches whatever that address was, so the page wakes up as it was drawn.
export const Route = createFileRoute("/$")({ component: NotFound });

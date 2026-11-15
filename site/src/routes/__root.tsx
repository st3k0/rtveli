import type { ReactNode } from "react";
import { HeadContent, Outlet, Scripts, createRootRoute } from "@tanstack/react-router";
import { Footer } from "../components/Footer";
import { Header } from "../components/Header";
import { TAGLINE } from "../content";
import appCss from "../styles.css?url";

const DESCRIPTION =
  "Rtveli is a desktop app where a team of AI agents works together on your own computer, on the AI plans you already have. Agents hand work to each other, ask before they act, and work on branches of their own.";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1" },
      { title: `Rtveli: ${TAGLINE}` },
      { name: "description", content: DESCRIPTION },
      { name: "theme-color", content: "#18181b" },
      { property: "og:title", content: "Rtveli" },
      { property: "og:description", content: TAGLINE },
      { property: "og:type", content: "website" },
      { property: "og:image", content: "/shots/team.png" },
    ],
    links: [
      { rel: "stylesheet", href: appCss },
      { rel: "icon", type: "image/svg+xml", href: "/icon.svg" },
    ],
  }),
  component: RootComponent,
});

function RootComponent() {
  return (
    <RootDocument>
      <Header />
      <Outlet />
      <Footer />
    </RootDocument>
  );
}

function RootDocument({ children }: Readonly<{ children: ReactNode }>) {
  return (
    <html lang="en">
      <head>
        <HeadContent />
      </head>
      <body>
        <div className="root">{children}</div>
        <Scripts />
      </body>
    </html>
  );
}

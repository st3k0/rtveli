import { Link } from "@tanstack/react-router";
import { Avatar } from "./Avatar";
import { primary } from "./ui";

export function NotFound() {
  return (
    <main className="mx-auto flex min-h-[80vh] max-w-6xl flex-col items-center justify-center px-4 pt-24 text-center">
      <Avatar shape="cloud" color="gray" size={72} />
      <h1 className="mt-6 text-4xl font-medium tracking-tight">This page doesn't exist.</h1>
      <p className="mt-3 text-muted">The address may be mistyped, or the page may have moved.</p>
      <Link to="/" className={`${primary} mt-8`}>
        Go to the home page
      </Link>
    </main>
  );
}

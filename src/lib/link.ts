import { useHref, useInRouter } from "@solidjs/router";

/**
 * The href for an in-app link, in the form the router's history expects.
 *
 * Router 2 has no `<A>`; `useHref` renders "#/settings" from "/settings". Writing the
 * bare path instead looks fine in development, where Vite answers any unknown
 * path with index.html and the router picks the route up again - but the
 * packaged app treats it as a request for a file that does not exist, WebView2
 * loads the fallback document, the hash is empty, and "/" redirects to
 * /devices. A settings link then looks like it sent the user back to the
 * device list.
 *
 * The router primitives throw outside a router, and the page tests render a
 * page on its own, so the fallback keeps the same "#" form without needing one.
 */
export function useAppHref(path: () => string): () => string {
  const inRouter = useInRouter();
  return inRouter ? useHref(path) : () => `#${path()}`;
}

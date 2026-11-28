import { lazy, type ComponentType } from "react";
import type { Page } from "../lib/store";

// Heavy screens (code editor, canvas, TekSpace, HUB) load the first time they are opened.
// The sidebar starts the download on hover. Once a module is there, its page renders it directly:
// a `lazy` component suspends at least once, and React then keeps its fallback for ~300 ms, so a
// preloaded page would still show a spinner. The bundler caches each import.
const LOADERS = {
  playground: () => import("../features/playground/PlaygroundPage"),
  arena: () => import("../features/arena/ArenaPage"),
  boards: () => import("../features/whiteboard/BoardsPage"),
  space: () => import("../features/space/SpacePage"),
  hub: () => import("../features/hub/HubPage"),
  ideas: () => import("../features/hub/IdeasPage"),
  constellation: () => import("../features/hub/ConstellationPage"),
} satisfies Partial<Record<Page, () => Promise<{ default: ComponentType }>>>;
type LazyPage = keyof typeof LOADERS;

const ready = new Map<LazyPage, ComponentType>();
const load = (p: LazyPage) =>
  LOADERS[p]().then((m) => {
    ready.set(p, m.default);
    return m;
  });

/** The page `p`, rendered at once when its module is loaded, through `Suspense` otherwise. */
export function lazyPage(p: LazyPage): ComponentType {
  const Lazy = lazy(() => load(p));
  return function LazyScreen() {
    const Ready = ready.get(p);
    return Ready ? <Ready /> : <Lazy />;
  };
}

/** Starts loading the screens of `pages` that load lazily; a failure surfaces on the real open. */
export function preloadPages(pages: Page[]) {
  for (const p of pages) if (p in LOADERS && !ready.has(p as LazyPage)) void load(p as LazyPage).catch(() => undefined);
}

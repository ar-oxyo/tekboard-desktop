// HUB → Constellation: ideas, HUB projects, notes and skills on one map, joined by threads.
// The map fills the screen (nothing scrolls here, so the plain wheel zooms around the
// pointer), the camera is the Skill Tree's (`lib/camera.ts`), positions are kept once a node
// is placed or dragged. Groups are soft envelopes; Artix's suggestions are dotted threads that
// only become links when accepted. The plan view lists the same nodes without any drawing
// (light mode opens on it) and keeps every function through the side panel.
import { useQuery } from "@tanstack/react-query";
import { Check, Crosshair, Filter, List, Map as MapIcon, Minus, Plus, Search, Sparkles, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useLite } from "../../components/lite";
import { Menu, MenuChoice, MenuItem, MenuLabel, MenuSeparator } from "../../components/Menu";
import { Button, cn, EmptyState, ErrorNote, IconButton, Input, Notice, PageHeader, Spinner } from "../../components/ui";
import { api, asAppError, type IdeaCategory, type LinkSuggestion, type NodePlace } from "../../lib/api";
import { between, boundsOf, centreOn, fitBox, mapWheel, toWorld, visibleBox, zoomAt, type View } from "../../lib/camera";
import { usePref } from "../../lib/hooks";
import { CATEGORIES, categoryLabel, envelopePath, inRect, isFiltering, layout, nearestInDirection, NO_FILTERS, NODE_TYPES, placeLabels, planOf, scene as sceneOf, shownBy, typeLabel, type Filters, type NodeType, type Point, type Scene, type SceneNode } from "../../lib/hubIdeas";
import { t } from "../../lib/i18n";
import { useJob } from "../../lib/jobs";
import { useUi } from "../../lib/store";
import { IdeaArt, NODE_R, NodeMark } from "./marks";
import { MiniMark, NodePanel } from "./NodePanel";
import { suggestionKey, useHubActions, useHubGraph, useHubUi, useSkills } from "./useHub";

const still = () => document.documentElement.dataset.motion === "off" || window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export default function ConstellationPage() {
  const graph = useHubGraph();
  const skills = useSkills();
  const lite = useLite();
  const actions = useHubActions();
  const toast = useUi((s) => s.toast);
  const [picked, setPicked] = usePref<"map" | "plan" | null>("hub.view", null);
  const view = picked ?? (lite ? "plan" : "map");
  const [selected, setSelected] = useState<string[]>([]);
  const [filters, setFilters] = useState<Filters>(NO_FILTERS);

  // Artix's suggestions: a job; what it proposes stays here until accepted or refused.
  const job = useHubUi((s) => s.job);
  const setJob = useHubUi((s) => s.setJob);
  const dismissed = useHubUi((s) => s.dismissed);
  const dismiss = useHubUi((s) => s.dismiss);
  const j = useJob(job);
  const suggesting = job !== null && (!j.data || j.data.status === "running");
  const proposed = (j.data?.summary.suggestion as { links?: LinkSuggestion[] } | undefined)?.links;
  const suggestions = useMemo(() => (proposed ?? []).filter((s) => !dismissed.includes(suggestionKey(s))), [proposed, dismissed]);
  const jobError = j.data && j.data.status !== "running" && !proposed ? String(j.data.summary.error ?? t("Artix n'a pas pu répondre.")) : null;
  const provider = useQuery({ queryKey: ["ai-provider-status"], queryFn: api.aiProviderStatus, staleTime: 60_000 });
  const aiReady = provider.data ? provider.data.provider !== "none" && provider.data.configured : false;

  const scene = useMemo(() => (graph.data ? sceneOf(graph.data, skills.label, suggestions) : null), [graph.data, skills.label, suggestions]);
  const pos = useMemo(() => (scene ? layout(scene.nodes, scene.edges) : new Map<string, Point>()), [scene]);

  // Ideas and projects keep the place the layout gave them, so that a new node never moves
  // the others. Only nodes without a place are written, once.
  useEffect(() => {
    if (!scene) return;
    const places: NodePlace[] = scene.nodes.filter((n) => (n.ref.kind === "idea" || n.ref.kind === "project") && n.x === null && pos.has(n.key)).map((n) => ({ kind: n.ref.kind, id: n.ref.id, ...pos.get(n.key)! }));
    if (places.length) void actions.place(places);
  }, [scene, pos]); // eslint-disable-line react-hooks/exhaustive-deps

  // Selection follows the graph (a deleted idea leaves it).
  useEffect(() => {
    if (scene) setSelected((s) => (s.every((k) => scene.byKey.has(k)) ? s : s.filter((k) => scene.byKey.has(k))));
  }, [scene]);

  const suggest = async () => {
    try {
      setJob(await api.hubLinksSuggest());
    } catch (e) {
      toast({ kind: "error", title: t("Artix n'est pas disponible"), detail: asAppError(e).message });
    }
  };
  const accept = (s: LinkSuggestion) => {
    void actions.link(s.a, s.b, "suggested", s.reason).then(() => dismiss(s), () => undefined);
  };

  const empty = graph.data && scene && scene.nodes.length === 0;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <PageHeader
        title={t("Constellation")}
        actions={
          !empty && (
            <>
              <Button size="sm" variant="ghost" icon={<Sparkles className="size-3.5" />} busy={suggesting} disabled={!aiReady || suggesting} disabledReason={suggesting ? t("Artix lit tes idées") : t("Choisis un fournisseur d'IA dans Réglages → Artix")} onClick={() => void suggest()}>
                {t("Proposer des liens")}
              </Button>
              <div role="radiogroup" aria-label={t("Affichage")} className="flex rounded-(--btn-radius) border border-line p-0.5">
                {(["map", "plan"] as const).map((v) => (
                  <button key={v} type="button" role="radio" aria-checked={view === v} onClick={() => setPicked(v)} className={cn("flex h-6 items-center gap-1.5 rounded-[4px] px-2 text-xs transition-colors duration-(--dur-fast)", view === v ? "bg-ink/8 text-fg" : "text-muted hover:text-fg")}>
                    {v === "map" ? <MapIcon className="size-3.5" /> : <List className="size-3.5" />}
                    {v === "map" ? t("Carte") : t("Plan")}
                  </button>
                ))}
              </div>
            </>
          )
        }
      />
      {graph.error ? (
        <div className="mx-auto w-full max-w-[1360px] px-10">
          <ErrorNote title={t("Constellation illisible")}>{asAppError(graph.error).message}</ErrorNote>
        </div>
      ) : !graph.data || !scene ? (
        <p className="flex items-center gap-2 px-10 py-16 text-muted">
          <Spinner /> {t("Lecture…")}
        </p>
      ) : empty ? (
        <EmptyState icon={<IdeaArt variant="map" />} title={t("Rien à relier pour l'instant")} action={<Button onClick={() => useUi.getState().setPage("ideas")}>{t("Noter une idée")}</Button>}>
          {t("Chaque idée notée, chaque projet HUB arrive ici. Tu les relies, tu les regroupes, tu vois ce qui se nourrit.")}
        </EmptyState>
      ) : (
        <div className="relative flex min-h-0 flex-1 border-t border-line">
          {view === "map" ? <MapView scene={scene} pos={pos} groups={graph.data.groups} selected={selected} setSelected={setSelected} filters={filters} setFilters={setFilters} /> : <PlanView scene={scene} groups={graph.data.groups} selected={selected} setSelected={setSelected} filters={filters} setFilters={setFilters} />}
          <aside className={cn("w-[340px] shrink-0 overflow-x-hidden overflow-y-auto border-l border-line bg-panel p-5", "@max-[52rem]:absolute @max-[52rem]:inset-y-0 @max-[52rem]:right-0 @max-[52rem]:z-10 @max-[52rem]:shadow-pop", !selected.length && !suggestions.length && !suggesting && "@max-[52rem]:hidden")} aria-label={t("Détails")}>
            {jobError && (
              <Notice tone="warn" className="mb-4" action={<IconButton label={t("Fermer")} onClick={() => setJob(null)}><X className="size-3.5" /></IconButton>}>
                {jobError}
              </Notice>
            )}
            <NodePanel graph={graph.data} scene={scene} selected={selected} suggestions={suggestions} suggesting={suggesting} onPick={(k) => setSelected([k])} onClear={() => setSelected([])} onAccept={accept} onRefuse={dismiss} />
          </aside>
        </div>
      )}
    </div>
  );
}

// ───────────────────────────── filters ─────────────────────────────

function FilterBar({ filters, setFilters, scene }: { filters: Filters; setFilters: (f: Filters) => void; scene: Scene }) {
  const types = NODE_TYPES.filter((nt) => scene.nodes.some((n) => n.type === nt.id));
  const toggle = <T,>(set: Set<T>, v: T) => {
    const next = new Set(set);
    if (next.has(v)) next.delete(v);
    else next.add(v);
    return next;
  };
  const count = filters.categories.size + filters.types.size;
  return (
    <div className="flex items-center gap-1.5">
      <div className="relative">
        <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
        <Input className="h-8 w-52 pl-8 text-sm" placeholder={t("Chercher un nœud")} aria-label={t("Chercher un nœud")} value={filters.query} onChange={(e) => setFilters({ ...filters, query: e.target.value })} onKeyDown={(e) => e.key === "Escape" && setFilters({ ...filters, query: "" })} />
      </div>
      <Menu
        align="start"
        trigger={
          <Button size="sm" icon={<Filter className="size-3.5" />} className="h-8 bg-surface">
            {count ? t("Filtres · {n}", { n: count }) : t("Filtres")}
          </Button>
        }
      >
        <MenuLabel>{t("Éléments")}</MenuLabel>
        {types.map((nt) => (
          <MenuChoice key={nt.id} checked={filters.types.has(nt.id)} onSelect={() => setFilters({ ...filters, types: toggle(filters.types, nt.id as NodeType) })}>
            {nt.label}
          </MenuChoice>
        ))}
        <MenuSeparator />
        <MenuLabel>{t("Catégories d'idées")}</MenuLabel>
        {CATEGORIES.map((c) => (
          <MenuChoice key={c.id} checked={filters.categories.has(c.id)} onSelect={() => setFilters({ ...filters, categories: toggle(filters.categories, c.id as IdeaCategory) })}>
            {c.label}
          </MenuChoice>
        ))}
        {isFiltering(filters) && (
          <>
            <MenuSeparator />
            <MenuItem icon={<X className="size-3.5" />} onSelect={() => setFilters(NO_FILTERS)}>
              {t("Tout afficher")}
            </MenuItem>
          </>
        )}
      </Menu>
    </div>
  );
}

// ───────────────────────────── the map ─────────────────────────────

type Drag =
  | { kind: "pan"; sx: number; sy: number; vx: number; vy: number; moved: boolean; shift: boolean }
  | { kind: "node"; key: string; sx: number; sy: number; start: Map<string, Point>; moved: boolean; shift: boolean }
  | { kind: "rect"; a: Point; moved: boolean }
  | { kind: "link"; from: string; moved: boolean };

interface MapProps {
  scene: Scene;
  pos: Map<string, Point>;
  groups: Array<{ id: number; name: string; color: string }>;
  selected: string[];
  setSelected: (s: string[] | ((s: string[]) => string[])) => void;
  filters: Filters;
  setFilters: (f: Filters) => void;
}

function MapView({ scene, pos: laid, groups, selected, setSelected, filters, setFilters }: MapProps) {
  const actions = useHubActions();
  const reveal = useHubUi((s) => s.reveal);
  const setReveal = useHubUi((s) => s.setReveal);
  const box = useRef<HTMLDivElement>(null);
  const svg = useRef<SVGSVGElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [view, setView] = useState<View>({ x: 0, y: 0, k: 1 });
  const live = useRef(view);
  live.current = view;
  const anim = useRef<number | null>(null);
  const drag = useRef<Drag | null>(null);
  /** Positions while a node is dragged, until they are saved. */
  const [moving, setMoving] = useState<Map<string, Point>>(new Map());
  const [rect, setRect] = useState<{ a: Point; b: Point } | null>(null);
  const [thread, setThread] = useState<{ from: string; to: Point } | null>(null);
  /** "L": the next node chosen is linked to this one. */
  const [linking, setLinking] = useState<string | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  const [writing, setWriting] = useState<Point | null>(null);
  const [fresh, setFresh] = useState<Set<string>>(new Set());
  const known = useRef<Set<string> | null>(null);

  const pos = useMemo(() => {
    if (!moving.size) return laid;
    const m = new Map(laid);
    for (const [k, p] of moving) m.set(k, p);
    return m;
  }, [laid, moving]);
  const shown = useMemo(() => new Set(scene.nodes.filter((n) => shownBy(n, filters)).map((n) => n.key)), [scene, filters]);
  const sel = useMemo(() => new Set(selected), [selected]);

  // Nodes that appear while the map is open land with a small press (not on first display).
  useEffect(() => {
    const keys = new Set(scene.nodes.map((n) => n.key));
    if (known.current) {
      const added = [...keys].filter((k) => !known.current!.has(k));
      if (added.length) setFresh(new Set(added));
    }
    known.current = keys;
  }, [scene]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const stop = () => {
    if (anim.current) cancelAnimationFrame(anim.current);
    anim.current = null;
  };
  const glide = (to: View, smooth = true) => {
    stop();
    if (!smooth || still()) return setView(to);
    const from = live.current;
    const t0 = performance.now();
    const tick = (now: number) => {
      const q = Math.min(1, (now - t0) / 420);
      setView(between(from, to, 1 - Math.pow(1 - q, 3), size.w, size.h));
      anim.current = q < 1 ? requestAnimationFrame(tick) : null;
    };
    anim.current = requestAnimationFrame(tick);
  };
  const fitAll = (smooth = true) => {
    const pts = [...pos].filter(([k]) => shown.has(k)).map(([, p]) => p);
    glide(fitBox(boundsOf(pts.length ? pts : [...pos.values()], 90), size.w, size.h, 48, 1.4), smooth);
  };
  const centreKey = (key: string, smooth = true) => {
    const p = pos.get(key);
    if (p) glide(centreOn(p.x, p.y, Math.max(live.current.k, 0.9), size.w, size.h), smooth);
  };
  // First display: everything in view, or the node asked for (from Ideas, a project, a link).
  const framed = useRef(false);
  useEffect(() => {
    if (size.w === 0) return;
    if (reveal && pos.has(reveal)) {
      setSelected([reveal]);
      setFocus(reveal);
      centreKey(reveal, framed.current);
      setReveal(null);
    } else if (!framed.current) fitAll(false);
    framed.current = true;
  }, [size.w, size.h, reveal]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => stop, []);

  // Native, non-passive: the plain wheel zooms here, nothing else scrolls under the map.
  useEffect(() => {
    const el = svg.current;
    if (!el) return;
    const on = (e: WheelEvent) => {
      const a = mapWheel(e);
      if (a.kind === "none") return;
      e.preventDefault();
      stop();
      const r = el.getBoundingClientRect();
      setView((v) => (a.kind === "zoom" ? zoomAt(v, a.factor, e.clientX - r.left, e.clientY - r.top) : { ...v, x: v.x + a.dx, y: v.y + a.dy }));
    };
    el.addEventListener("wheel", on, { passive: false });
    return () => el.removeEventListener("wheel", on);
  }, []);

  const local = (e: { clientX: number; clientY: number }) => {
    const r = svg.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const world = (e: { clientX: number; clientY: number }) => {
    const l = local(e);
    return toWorld(live.current, l.x, l.y);
  };
  /** The node under a world point, if any. */
  const hit = (p: Point, except?: string): string | null => {
    let best: string | null = null;
    let dist = Infinity;
    for (const n of scene.nodes) {
      if (n.key === except || !shown.has(n.key)) continue;
      const q = pos.get(n.key);
      if (!q) continue;
      const d = Math.hypot(q.x - p.x, q.y - p.y);
      if (d < NODE_R[n.type] + 10 / live.current.k && d < dist) {
        dist = d;
        best = n.key;
      }
    }
    return best;
  };
  const linkTo = (from: string, to: string) => {
    const a = scene.byKey.get(from);
    const b = scene.byKey.get(to);
    if (a && b && from !== to) void actions.link(a.ref, b.ref).then(() => setSelected([to]), () => undefined);
  };
  const choose = (key: string, shift: boolean) => {
    if (linking) {
      if (key !== linking) linkTo(linking, key);
      setLinking(null);
      return;
    }
    setFocus(key);
    setSelected((s) => (shift ? (s.includes(key) ? s.filter((k) => k !== key) : [...s, key]) : [key]));
  };

  function downBackground(e: ReactPointerEvent) {
    if (e.button !== 0) return;
    stop();
    if (e.shiftKey) drag.current = { kind: "rect", a: world(e), moved: false };
    else drag.current = { kind: "pan", sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y, moved: false, shift: false };
  }
  function downNode(e: ReactPointerEvent, key: string) {
    if (e.button !== 0) return;
    e.stopPropagation();
    stop();
    const keys = sel.has(key) ? selected : [key];
    drag.current = { kind: "node", key, sx: e.clientX, sy: e.clientY, start: new Map(keys.map((k) => [k, pos.get(k)!]).filter(([, p]) => !!p) as Array<[string, Point]>), moved: false, shift: e.shiftKey };
  }
  function downHandle(e: ReactPointerEvent, key: string) {
    if (e.button !== 0) return;
    e.stopPropagation();
    drag.current = { kind: "link", from: key, moved: false };
    setThread({ from: key, to: pos.get(key)! });
  }
  function move(e: ReactPointerEvent) {
    const d = drag.current;
    if (!d) return;
    if (d.kind === "pan" || d.kind === "node") {
      const dx = e.clientX - d.sx;
      const dy = e.clientY - d.sy;
      if (!d.moved && Math.abs(dx) + Math.abs(dy) < 4) return;
      // Captured only once it is a drag: capturing on press would steal the click.
      if (!d.moved) svg.current?.setPointerCapture?.(e.pointerId);
      d.moved = true;
      if (d.kind === "pan") setView((v) => ({ ...v, x: d.vx + dx, y: d.vy + dy }));
      else {
        const k = live.current.k;
        setMoving(new Map([...d.start].map(([key, p]) => [key, { x: Math.round(p.x + dx / k), y: Math.round(p.y + dy / k) }])));
      }
    } else if (d.kind === "rect") {
      if (!d.moved) svg.current?.setPointerCapture?.(e.pointerId);
      d.moved = true;
      setRect({ a: d.a, b: world(e) });
    } else {
      if (!d.moved) svg.current?.setPointerCapture?.(e.pointerId);
      d.moved = true;
      setThread({ from: d.from, to: world(e) });
    }
  }
  function up(e: ReactPointerEvent) {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    if (d.kind === "pan") {
      if (!d.moved) {
        setSelected([]);
        setLinking(null);
      }
    } else if (d.kind === "node") {
      if (!d.moved) return choose(d.key, d.shift || e.shiftKey);
      const places: NodePlace[] = [...moving].flatMap(([key, p]) => {
        const n = scene.byKey.get(key);
        return n ? [{ kind: n.ref.kind, id: n.ref.id, x: p.x, y: p.y }] : [];
      });
      void actions.place(places).finally(() => setMoving(new Map()));
    } else if (d.kind === "rect") {
      if (rect) {
        const inside = inRect(new Map([...pos].filter(([k]) => shown.has(k))), rect.a, rect.b);
        setSelected((s) => [...new Set([...s, ...inside])]);
      }
      setRect(null);
    } else {
      setThread(null);
      const to = d.moved ? hit(world(e), d.from) : null;
      if (to) linkTo(d.from, to);
    }
  }

  const zoom = (f: number) => {
    stop();
    setView((v) => zoomAt(v, f, size.w / 2, size.h / 2));
  };
  function key(e: React.KeyboardEvent) {
    if (e.target !== svg.current) return;
    const k = e.key;
    const arrows: Record<string, "left" | "right" | "up" | "down"> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" };
    if (arrows[k]) {
      const candidates = [...pos].filter(([key]) => shown.has(key)).map(([key, p]) => ({ key, ...p }));
      const from = focus && pos.get(focus);
      let next: string | null;
      if (!from) {
        const c = toWorld(view, size.w / 2, size.h / 2);
        next = candidates.sort((a, b) => Math.hypot(a.x - c.x, a.y - c.y) - Math.hypot(b.x - c.x, b.y - c.y))[0]?.key ?? null;
      } else next = nearestInDirection(from, candidates, arrows[k]);
      if (next) {
        setFocus(next);
        const p = pos.get(next)!;
        const s = { x: p.x * view.k + view.x, y: p.y * view.k + view.y };
        if (s.x < 60 || s.y < 60 || s.x > size.w - 60 || s.y > size.h - 60) centreKey(next);
      }
    } else if (k === "Enter" || k === " ") {
      if (focus) choose(focus, e.shiftKey);
    } else if (k === "Escape") {
      if (linking) setLinking(null);
      else if (writing) setWriting(null);
      else setSelected([]);
    } else if (k.toLowerCase() === "l") {
      const from = focus ?? (selected.length === 1 ? selected[0] : null);
      if (from) setLinking(from);
    } else if (k === "+" || k === "=") zoom(1.25);
    else if (k === "-") zoom(0.8);
    else if (k === "0" || k.toLowerCase() === "f") fitAll();
    else if (k.toLowerCase() === "n") setWriting(toWorld(view, size.w / 2, size.h / 2));
    else return;
    e.preventDefault();
  }

  const lod = view.k < 0.42 ? "far" : view.k < 0.75 ? "mid" : "near";
  // Labels never overlap: placed in screen pixels, chosen and hovered nodes first (lib/hubIdeas.ts).
  const kq = Math.round(view.k * 50) / 50;
  const labels = useMemo(() => {
    const keep = new Set([...selected, ...(hover ? [hover] : []), ...(focus ? [focus] : [])]);
    return placeLabels(scene.nodes.filter((n) => shown.has(n.key)), pos, kq, (n) => NODE_R[n.type], keep, lod);
  }, [scene, shown, pos, kq, selected, hover, focus, lod]);
  const single = selected.length === 1 ? selected[0] : null;
  const touching = (e: { a: string; b: string }) => sel.has(e.a) || sel.has(e.b);
  const linkingNode = linking ? scene.byKey.get(linking) : null;

  return (
    <div ref={box} className="atelier relative min-w-0 flex-1 overflow-hidden">
      <svg
        ref={svg}
        width={size.w}
        height={size.h}
        tabIndex={0}
        data-lod={lod}
        className={cn("cst block touch-none select-none outline-none", linking ? "cursor-crosshair" : "cursor-grab active:cursor-grabbing")}
        onPointerDown={downBackground}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={() => {
          drag.current = null;
          setRect(null);
          setThread(null);
          setMoving(new Map());
        }}
        onDoubleClick={(e) => e.target === svg.current && setWriting(world(e))}
        onKeyDown={key}
        role="application"
        aria-roledescription={t("carte des idées")}
        aria-label={t("Constellation · flèches pour passer d'un nœud à l'autre, Entrée pour le choisir, L pour le relier, N pour une nouvelle idée, 0 pour recentrer")}
      >
        <g className="cst-world" transform={`translate(${view.x} ${view.y}) scale(${view.k})`} style={{ ["--k" as never]: view.k }}>
          {groups.map((g) => {
            const pts = scene.nodes.filter((n) => n.group === g.id && shown.has(n.key)).map((n) => pos.get(n.key)).filter((p): p is Point => !!p);
            if (!pts.length) return null;
            const top = pts.reduce((a, b) => (b.y < a.y ? b : a));
            return (
              <g key={g.id}>
                <path d={envelopePath(pts)} className="cst-envelope" fill={`var(--riso-${g.color})`} stroke={`var(--riso-${g.color})`} strokeWidth={84} opacity={0.13} />
                <text x={top.x} y={top.y - 46} textAnchor="middle" className="cst-label cst-keep cst-group">
                  {g.name}
                </text>
              </g>
            );
          })}
          {scene.edges.map((e) => {
            const a = pos.get(e.a);
            const b = pos.get(e.b);
            if (!a || !b) return null;
            const dim = !shown.has(e.a) || !shown.has(e.b);
            return (
              <g key={e.key} opacity={dim ? 0.15 : 1}>
                <line x1={a.x} y1={a.y} x2={b.x} y2={b.y} className={cn("cst-edge", e.suggestion && "is-suggestion", !e.suggestion && touching(e) && "is-on")}>
                  <title>{e.suggestion ? t("Suggestion d'Artix : {r}", { r: e.suggestion.reason }) : e.link?.reason || undefined}</title>
                </line>
                {e.suggestion && (
                  <text x={(a.x + b.x) / 2} y={(a.y + b.y) / 2} dy="-0.5em" textAnchor="middle" className="cst-tag">
                    {t("Suggestion")}
                  </text>
                )}
              </g>
            );
          })}
          {thread && pos.get(thread.from) && <line x1={pos.get(thread.from)!.x} y1={pos.get(thread.from)!.y} x2={thread.to.x} y2={thread.to.y} className="cst-edge is-suggestion" />}
          {scene.nodes.map((n) => {
            const p = pos.get(n.key);
            if (!p) return null;
            const r = NODE_R[n.type];
            const on = sel.has(n.key);
            const lbl = labels.get(n.key);
            return (
              <g key={n.key} transform={`translate(${p.x} ${p.y})`} className={cn("cst-node", !shown.has(n.key) && "is-dim")} onPointerDown={(e) => downNode(e, n.key)} onPointerEnter={() => setHover(n.key)} onPointerLeave={() => setHover((h) => (h === n.key ? null : h))}>
                <title>{n.label}</title>
                <g className={cn(fresh.has(n.key) && "cst-new")}>
                  <NodeMark type={n.type} maturity={n.maturity} seed={n.key} cover={n.cover} became={!!n.became} />
                </g>
                {on && <circle r={r + 5} className="cst-ring" />}
                {focus === n.key && <circle r={r + 9} className="cst-focus" />}
                {lbl && (
                  <text y={lbl.side === "below" ? r : -r} dy={lbl.side === "below" ? "1.35em" : "-0.6em"} textAnchor="middle" className="cst-label cst-keep">
                    {lbl.text}
                  </text>
                )}
                {lbl?.sub && (
                  <text y={r} dy="2.75em" textAnchor="middle" className="cst-sub">
                    {n.type === "idea" && n.category ? categoryLabel(n.category) : typeLabel(n.type)}
                  </text>
                )}
              </g>
            );
          })}
          {single && !moving.size && !thread && pos.get(single) && (
            <g transform={`translate(${pos.get(single)!.x + NODE_R[scene.byKey.get(single)!.type] + 12 / view.k} ${pos.get(single)!.y})`} className="cursor-crosshair" onPointerDown={(e) => downHandle(e, single)}>
              <title>{t("Tirer pour relier à un autre nœud")}</title>
              <circle r={9 / view.k} fill="transparent" />
              <circle r={4.5 / view.k} className="cst-handle" />
            </g>
          )}
          {rect && <rect x={Math.min(rect.a.x, rect.b.x)} y={Math.min(rect.a.y, rect.b.y)} width={Math.abs(rect.a.x - rect.b.x)} height={Math.abs(rect.a.y - rect.b.y)} className="cst-lasso" />}
        </g>
      </svg>

      <div className="pointer-events-none absolute inset-x-4 top-4 flex flex-wrap items-start gap-2">
        <div className="pointer-events-auto">
          <FilterBar filters={filters} setFilters={setFilters} scene={scene} />
        </div>
        <span className="flex-1" />
        <div className="pointer-events-auto">
          <Button variant="primary" size="sm" icon={<Plus className="size-3.5" />} onClick={() => setWriting(toWorld(view, size.w / 2, size.h / 2))}>
            {t("Nouvelle idée")}
          </Button>
        </div>
      </div>
      {(linkingNode || writing) && (
        <div className="absolute top-16 left-1/2 z-10 w-[min(440px,calc(100%-2rem))] -translate-x-1/2">
          {linkingNode ? (
            <Notice action={<IconButton label={t("Annuler")} onClick={() => setLinking(null)}><X className="size-3.5" /></IconButton>}>{t("Choisis le nœud à relier à « {n} » (Échap pour annuler)", { n: linkingNode.label })}</Notice>
          ) : (
            writing && <NewIdea at={writing} onDone={(key) => {
              setWriting(null);
              if (key) {
                setSelected([key]);
                setFocus(key);
              }
              svg.current?.focus();
            }} />
          )}
        </div>
      )}
      <div className="absolute bottom-4 left-4">
        <MiniMap pos={pos} shown={shown} scene={scene} view={view} size={size} onCentre={(p) => glide(centreOn(p.x, p.y, view.k, size.w, size.h), false)} />
      </div>
      <div className="absolute right-4 bottom-4 flex items-center gap-1 rounded-(--btn-radius) border border-line bg-surface p-0.5">
        <IconButton label={t("Dézoomer (-)")} onClick={() => zoom(0.8)}>
          <Minus className="size-4" />
        </IconButton>
        <span className="w-11 text-center font-mono text-2xs text-faint tabular-nums">{Math.round(view.k * 100)} %</span>
        <IconButton label={t("Zoomer (+)")} onClick={() => zoom(1.25)}>
          <Plus className="size-4" />
        </IconButton>
        <span className="mx-0.5 h-4 w-px bg-line" />
        <Button size="sm" variant="ghost" icon={<Crosshair className="size-3.5" />} onClick={() => fitAll()} title={t("Tout voir (0)")}>
          {t("Recentrer")}
        </Button>
      </div>
    </div>
  );
}

/** A new idea, typed where it will sit on the map. */
function NewIdea({ at, onDone }: { at: Point; onDone: (key: string | null) => void }) {
  const actions = useHubActions();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="flex items-center gap-1.5 rounded-(--radius-card) bg-raised p-1.5 shadow-pop"
      onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim()) return;
        setBusy(true);
        void actions.create(text.trim(), { x: Math.round(at.x), y: Math.round(at.y) }).then((i) => onDone(`idea:${i.id}`), () => setBusy(false));
      }}
    >
      <Input autoFocus className="h-8 flex-1" value={text} placeholder={t("Nouvelle idée, ici")} aria-label={t("Nouvelle idée")} maxLength={200} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Escape" && onDone(null)} />
      <IconButton label={t("Noter")} type="submit" disabled={busy || !text.trim()}>
        {busy ? <Spinner className="size-3.5" /> : <Check className="size-4" />}
      </IconButton>
      <IconButton label={t("Annuler")} onClick={() => onDone(null)}>
        <X className="size-4" />
      </IconButton>
    </form>
  );
}

const MINI = { w: 168, h: 108 };

/** The whole map in small, the part on screen framed in blue; a click moves the view there. */
function MiniMap({ pos, shown, scene, view, size, onCentre }: { pos: Map<string, Point>; shown: Set<string>; scene: Scene; view: View; size: { w: number; h: number }; onCentre: (p: Point) => void }) {
  const pts = [...pos.values()];
  if (pts.length < 2 || size.w === 0) return null;
  const b = boundsOf(pts, 140);
  const s = Math.min(MINI.w / b.w, MINI.h / b.h);
  const ox = (MINI.w - b.w * s) / 2;
  const oy = (MINI.h - b.h * s) / 2;
  const v = visibleBox(view, size.w, size.h);
  const at = (p: Point) => ({ x: ox + (p.x - b.x) * s, y: oy + (p.y - b.y) * s });
  const go = (e: ReactPointerEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    onCentre({ x: b.x + (e.clientX - r.left - ox) / s, y: b.y + (e.clientY - r.top - oy) / s });
  };
  const vx = Math.max(0, at({ x: v.x, y: v.y }).x);
  const vy = Math.max(0, at({ x: v.x, y: v.y }).y);
  const vx2 = Math.min(MINI.w, at({ x: v.x + v.w, y: v.y + v.h }).x);
  const vy2 = Math.min(MINI.h, at({ x: v.x + v.w, y: v.y + v.h }).y);
  return (
    <svg
      width={MINI.w}
      height={MINI.h}
      className="block cursor-pointer rounded-(--btn-radius) border border-line bg-surface"
      role="img"
      aria-label={t("Mini-carte : clique pour y aller")}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        go(e);
      }}
      onPointerMove={(e) => e.buttons === 1 && go(e)}
    >
      {scene.nodes.map((n) => {
        const p = pos.get(n.key);
        if (!p) return null;
        const q = at(p);
        return <circle key={n.key} cx={q.x} cy={q.y} r={n.type === "project" ? 2.6 : 1.8} fill="var(--color-fg)" opacity={shown.has(n.key) ? 0.75 : 0.2} />;
      })}
      {vx2 > vx && vy2 > vy && <rect x={vx} y={vy} width={vx2 - vx} height={vy2 - vy} fill="none" stroke="var(--color-accent)" strokeWidth={1.25} rx={2} />}
    </svg>
  );
}

// ───────────────────────────── the plan ─────────────────────────────

/** The same nodes as a list: by group, then the other kinds; each with what it is linked to. */
function PlanView({ scene, groups, selected, setSelected, filters, setFilters }: Omit<MapProps, "pos">) {
  const sections = planOf(scene, groups)
    .map((s) => ({ ...s, nodes: s.nodes.filter((n) => shownBy(n, filters)) }))
    .filter((s) => s.nodes.length);
  const linked = (n: SceneNode) =>
    scene.edges
      .filter((e) => e.link && (e.a === n.key || e.b === n.key))
      .map((e) => scene.byKey.get(e.a === n.key ? e.b : e.a))
      .filter((x): x is SceneNode => !!x);
  return (
    <div className="min-w-0 flex-1 overflow-y-auto px-10 pt-5 pb-12">
      <div className="mb-6">
        <FilterBar filters={filters} setFilters={setFilters} scene={scene} />
      </div>
      {!sections.length && <p className="py-8 text-sm text-faint">{t("Rien ne correspond à ces filtres.")}</p>}
      <div className="flex max-w-3xl flex-col gap-9">
        {sections.map((s) => (
          <section key={s.id}>
            <h2 className="border-b border-line pb-1.5 text-sm font-semibold text-fg">
              {s.title} <span className="ml-1 font-normal text-faint">{s.nodes.length}</span>
            </h2>
            <ul>
              {s.nodes.map((n) => {
                const others = linked(n);
                const on = selected.includes(n.key);
                return (
                  <li key={n.key}>
                    <button
                      type="button"
                      aria-pressed={on}
                      onClick={(e) => setSelected((cur) => (e.shiftKey ? (cur.includes(n.key) ? cur.filter((k) => k !== n.key) : [...cur, n.key]) : [n.key]))}
                      className={cn("ink-row flex min-h-10 w-full items-center gap-3 border-b border-line px-2 py-1.5 text-left", on && "bg-accent-soft")}
                    >
                      <MiniMark n={n} size={18} />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm text-fg">{n.label}</span>
                        {others.length > 0 && <span className="block truncate text-xs text-faint">{t("Relié à {list}", { list: others.map((o) => o.label).join(", ") })}</span>}
                      </span>
                      <span className="shrink-0 text-xs text-faint">{n.type === "idea" && n.category ? categoryLabel(n.category) : typeLabel(n.type)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

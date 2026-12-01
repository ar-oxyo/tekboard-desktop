// HUB → Idées: note an idea in one line (its category guessed by simple rules, changeable),
// find it in the HUB inbox with the other fresh ones, and develop it in the Lab beside the
// list until it is ready to become a project. Everything an idea can do on the constellation
// is here too (links, group, maturity, Idea Fusion is on the map's multi-selection).
import { useQuery } from "@tanstack/react-query";
import { Inbox as InboxIcon, Orbit, Plus, Rocket } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Hint, useLite } from "../../components/lite";
import { Select } from "../../components/Select";
import { Button, cn, EmptyState, ErrorNote, IconButton, PageHeader, Section, Skeleton } from "../../components/ui";
import { api, asAppError, type Idea, type IdeaCategory } from "../../lib/api";
import { CATEGORIES, categoryLabel, developing, fresh, guessCategory, scene as sceneOf, type SceneNode } from "../../lib/hubIdeas";
import { locale, plural, t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { IdeaArt } from "./marks";
import { IdeaDetails, MiniMark } from "./NodePanel";
import { showOnMap, useHubActions, useHubGraph, useHubUi, useSkills } from "./useHub";

const AUTO = "auto";

export default function IdeasPage() {
  const graph = useHubGraph();
  const skills = useSkills();
  const lab = useHubUi((s) => s.lab);
  const setLab = useHubUi((s) => s.setLab);
  const scene = useMemo(() => (graph.data ? sceneOf(graph.data, skills.label) : null), [graph.data, skills.label]);
  const ideas = useMemo(() => (graph.data?.ideas ?? []).filter((i) => i.kind === "idea"), [graph.data]);
  const inbox = fresh(ideas);
  const growing = developing(ideas);
  const projects = ideas.filter((i) => i.projectId !== null).sort((a, b) => b.updatedAt - a.updatedAt);
  const open = lab !== null ? graph.data?.ideas.find((i) => i.id === lab) : undefined;
  const [fresher, setFresher] = useState<number | null>(null);
  // The Lab follows the list: a deleted idea closes it.
  useEffect(() => {
    if (lab !== null && graph.data && !graph.data.ideas.some((i) => i.id === lab)) setLab(null);
  }, [lab, graph.data, setLab]);

  return (
    <>
      <PageHeader
        title={t("Idées")}
        subtitle={ideas.length ? `${plural(inbox.length, "{n} à trier", "{n} à trier")} · ${plural(growing.length, "{n} en développement", "{n} en développement")}` : undefined}
        actions={
          ideas.length > 0 ? (
            <Button variant="ghost" size="sm" icon={<Orbit className="size-3.5" />} onClick={() => useUi.getState().setPage("constellation")}>
              {t("Voir la constellation")}
            </Button>
          ) : undefined
        }
      />
      <Capture
        onNoted={(i) => {
          setFresher(i.id);
          if (lab === null) setLab(i.id);
        }}
      />
      {graph.error ? (
        <ErrorNote title={t("Idées illisibles")}>{asAppError(graph.error).message}</ErrorNote>
      ) : !graph.data || !scene ? (
        <Skeleton />
      ) : ideas.length === 0 ? (
        <EmptyState icon={<IdeaArt variant="seed" />} title={t("Ta première idée tient en une ligne")}>
          {t("Note-la au-dessus, telle qu'elle te vient. Tu la développeras ici, puis elle pourra devenir un projet HUB.")}
        </EmptyState>
      ) : (
        <div className="grid gap-x-12 gap-y-9 @[60rem]:grid-cols-[minmax(0,1fr)_minmax(0,1.1fr)]">
          <div className="flex min-w-0 flex-col gap-9">
            <Section title={t("Inbox")} meta={inbox.length ? String(inbox.length) : undefined}>
              {inbox.length ? (
                <IdeaList ideas={inbox} scene={scene.byKey} open={lab} fresher={fresher} onOpen={setLab} />
              ) : (
                <p className="py-3 text-sm text-faint">{t("Tout est trié. Les nouvelles idées arrivent ici.")}</p>
              )}
            </Section>
            {growing.length > 0 && (
              <Section title={t("En développement")} meta={String(growing.length)}>
                <IdeaList ideas={growing} scene={scene.byKey} open={lab} fresher={fresher} onOpen={setLab} />
              </Section>
            )}
            {projects.length > 0 && <Became ideas={projects} scene={scene.byKey} open={lab} onOpen={setLab} />}
          </div>
          <aside className="min-w-0 @[60rem]:sticky @[60rem]:top-6 @[60rem]:self-start" aria-label={t("Lab")}>
            <Section
              title={t("Lab")}
              action={
                open ? (
                  <IconButton label={t("Voir sur la constellation")} onClick={() => showOnMap(`idea:${open.id}`)}>
                    <Orbit className="size-4" />
                  </IconButton>
                ) : undefined
              }
            >
              <div className="pt-4">
                {open && scene.byKey.get(`idea:${open.id}`) ? (
                  <div key={open.id} className="item-in">
                    <IdeaDetails idea={open} node={scene.byKey.get(`idea:${open.id}`)!} scene={scene} graph={graph.data} onPick={(key) => (key.startsWith("idea:") ? setLab(Number(key.slice(5))) : showOnMap(key))} compact />
                  </div>
                ) : (
                  <EmptyState icon={<IdeaArt variant="lab" />} title={t("Choisis une idée à développer")}>
                    {t("Pour qui, quel problème, une première piste : écris ce qui te vient, relie-la à ce qui la nourrit, puis fais-en un projet quand elle est prête.")}
                  </EmptyState>
                )}
              </div>
            </Section>
          </aside>
        </div>
      )}
    </>
  );
}

/** The one-line capture at the top: Enter notes it, the category is guessed as you type. */
function Capture({ onNoted }: { onNoted: (i: Idea) => void }) {
  const actions = useHubActions();
  const lite = useLite();
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState<IdeaCategory | typeof AUTO>(AUTO);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const guessed = guessCategory(text);
  const category = chosen === AUTO ? guessed : chosen;
  const captures = useQuery({ queryKey: ["brain-count"], queryFn: api.brainCount });
  const submit = () => {
    const title = text.trim();
    if (busy) return;
    // Empty: the button stays lit (it is the screen's main action); it brings you back to the field.
    if (!title) return input.current?.focus();
    setBusy(true);
    void actions
      .create(title, { category })
      .then((i) => {
        setText("");
        setChosen(AUTO);
        onNoted(i);
      }, () => undefined)
      .finally(() => {
        setBusy(false);
        input.current?.focus();
      });
  };
  return (
    <section className="mb-9">
      <form
        className="atelier flex flex-wrap items-center gap-2 rounded-(--radius-card) border border-line bg-surface p-2 focus-within:border-accent"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          ref={input}
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("Une idée, une phrase, un problème, une techno…")}
          aria-label={t("Noter une idée")}
          maxLength={200}
          spellCheck
          className="h-10 min-w-48 flex-1 bg-transparent px-2.5 text-base text-fg outline-none placeholder:text-faint"
        />
        <Select<string>
          size="sm"
          className="w-44"
          value={chosen}
          label={t("Catégorie")}
          onChange={(v) => setChosen(v as IdeaCategory | typeof AUTO)}
          options={[{ value: AUTO, label: text.trim() ? t("Devinée : {c}", { c: categoryLabel(guessed) }) : t("Catégorie devinée") }, ...CATEGORIES.map((c) => ({ value: c.id, label: c.label }))]}
        />
        <Button type="submit" variant="primary" icon={<Plus className="size-4" />} busy={busy} title={text.trim() ? undefined : t("Écris ton idée d'abord")}>
          {t("Noter")}
        </Button>
      </form>
      <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1">
        {!lite && <Hint className="flex-1">{t("Entrée pour noter. La catégorie se devine à partir des mots, jamais par une IA ; change-la si elle tombe à côté.")}</Hint>}
        {(captures.data ?? 0) > 0 && (
          <button type="button" className="flex items-center gap-1.5 text-xs text-muted hover:text-fg" onClick={() => useUi.getState().openInbox()}>
            <InboxIcon className="size-3.5" />
            {plural(captures.data ?? 0, "{n} capture dans l'Inbox : envoie tes idées vers HUB", "{n} captures dans l'Inbox : envoie tes idées vers HUB")}
          </button>
        )}
      </div>
    </section>
  );
}

function ago(at: number): string {
  const d = new Date(at * 1000);
  const today = new Date();
  if (d.toDateString() === today.toDateString()) return d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  return d.toLocaleDateString(locale(), { day: "numeric", month: "short", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

/** Ideas as rows on hairlines: the maturity mark, the title, its category and date. */
function IdeaList({ ideas, scene, open, fresher, onOpen }: { ideas: Idea[]; scene: Map<string, SceneNode>; open: number | null; fresher?: number | null; onOpen: (id: number) => void }) {
  return (
    <ul>
      {ideas.map((i, rank) => {
        const n = scene.get(`idea:${i.id}`);
        return (
          <li key={i.id} className={cn("item-in", i.id === fresher && "anim-rise")} style={{ "--i": rank } as CSSProperties}>
            <button
              type="button"
              onClick={() => onOpen(i.id)}
              aria-current={open === i.id ? "true" : undefined}
              className={cn("ink-row flex min-h-11 w-full items-center gap-3 border-b border-line px-2 py-1.5 text-left", open === i.id && "bg-accent-soft")}
            >
              {n && <MiniMark n={n} size={18} />}
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm text-fg">{i.title}</span>
                {i.body && <span className="block truncate text-xs text-faint">{i.body.split("\n")[0]}</span>}
              </span>
              <span className="shrink-0 text-xs text-faint">{categoryLabel(i.category)}</span>
              <span className="w-14 shrink-0 text-right font-mono text-2xs text-faint tabular-nums">{ago(i.createdAt)}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Ideas that became projects: kept, folded, each pointing to its project. */
function Became({ ideas, scene, open, onOpen }: { ideas: Idea[]; scene: Map<string, SceneNode>; open: number | null; onOpen: (id: number) => void }) {
  const [shown, setShown] = useState(false);
  return (
    <div>
      <button type="button" onClick={() => setShown(!shown)} aria-expanded={shown} className="flex items-center gap-1.5 text-xs text-faint hover:text-muted">
        <Rocket className="size-3.5" />
        {plural(ideas.length, "{n} idée devenue projet", "{n} idées devenues projets")}
      </button>
      {shown && (
        <div className="anim-fade mt-2">
          <IdeaList ideas={ideas} scene={scene} open={open} onOpen={onOpen} />
        </div>
      )}
    </div>
  );
}

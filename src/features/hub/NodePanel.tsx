// What a selection on the constellation (or the plan) shows beside it: a node's details and
// actions, several nodes and what can be done with them together (Idea Fusion, a group), or
// Artix's pending link suggestions. Shared by the map and the plan so both keep every function.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, CircleDot, ExternalLink, FolderPlus, GitMerge, Inbox as InboxIcon, Link2, Network, Rocket, Trash2, Unlink, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Menu, MenuItem } from "../../components/Menu";
import { Select, type Option } from "../../components/Select";
import { Button, cn, IconButton, Input, Notice, Spinner } from "../../components/ui";
import { api, type HubGraph, type Idea, type IdeaCategory, type IdeaGroup, type IdeaMaturity, type LinkSuggestion, type NodeRef } from "../../lib/api";
import { CATEGORIES, categoryLabel, MATURITY, maturityLabel, NODE_TYPES, nodeKey, typeLabel, type Scene, type SceneNode } from "../../lib/hubIdeas";
import { stageLabel } from "../../lib/hub";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { Cover } from "../../components/print";
import { NodeMark } from "./marks";
import { openInLab, openProject, useHubActions, useSkills } from "./useHub";

export const GROUP_INKS: Array<{ id: IdeaGroup["color"]; label: string }> = [
  { id: "teal", label: t("Sarcelle") },
  { id: "aqua", label: t("Aqua") },
  { id: "sun", label: t("Tournesol") },
  { id: "pink", label: t("Rose fluo") },
  { id: "green", label: t("Vert") },
  { id: "red", label: t("Rouge vif") },
  { id: "ink", label: t("Noir") },
];

/** A small mark for lists (the same drawing as on the map). */
export function MiniMark({ n, size = 20 }: { n: SceneNode; size?: number }) {
  return (
    <svg viewBox="-24 -24 48 48" width={size} height={size} className="shrink-0" aria-hidden>
      <NodeMark type={n.type} maturity={n.maturity} seed={n.key} cover={n.cover} became={!!n.became} />
    </svg>
  );
}

/** Joins a node to another one, chosen among ideas, projects, recent captures and skills. */
export function LinkPicker({ from, scene, onLinked }: { from: SceneNode; scene: Scene; onLinked?: () => void }) {
  const actions = useHubActions();
  const skills = useSkills();
  const captures = useQuery({ queryKey: ["brain", "hub-picker"], queryFn: () => api.brainList({ view: "all", limit: 80 }), staleTime: 30_000 });
  const linked = useMemo(() => new Set(scene.edges.filter((e) => e.link && (e.a === from.key || e.b === from.key)).map((e) => (e.a === from.key ? e.b : e.a))), [scene, from.key]);
  const options = useMemo(() => {
    const out: Array<Option<string>> = [];
    const push = (key: string, label: string, group: string) => {
      if (key !== from.key && !linked.has(key)) out.push({ value: key, label, group });
    };
    for (const n of scene.nodes) if (n.ref.kind === "idea" || n.ref.kind === "project") push(n.key, n.label, n.ref.kind === "project" ? t("Projets HUB") : typeLabel(n.type));
    for (const c of captures.data ?? []) if (c.kind !== "task") push(`note:${c.id}`, c.title, t("Notes (Brain Dump)"));
    for (const s of skills.skills) push(`skill:${s.id}`, s.label, t("Compétences (Skill Tree)"));
    return out;
  }, [scene, captures.data, skills.skills, from.key, linked]);
  return (
    <Select<string>
      value={null}
      size="sm"
      search
      placeholder={t("Relier à…")}
      label={t("Relier à un autre élément")}
      options={options}
      empty={t("Rien ne correspond")}
      emptyState={{ text: t("Rien d'autre à relier pour l'instant") }}
      onChange={(key) => {
        const i = key.indexOf(":");
        void actions.link(from.ref, { kind: key.slice(0, i) as NodeRef["kind"], id: key.slice(i + 1) }).then(onLinked, () => undefined);
      }}
    />
  );
}

/** The three steps of an idea's maturity, as a row of ink marks that fill up. */
export function MaturityControl({ value, onChange }: { value: IdeaMaturity; onChange: (m: IdeaMaturity) => void }) {
  return (
    <div role="radiogroup" aria-label={t("Maturité")} className="flex gap-1">
      {MATURITY.map((m) => (
        <button
          key={m.id}
          type="button"
          role="radio"
          aria-checked={value === m.id}
          title={m.hint}
          onClick={() => onChange(m.id)}
          className={cn("flex h-7 items-center gap-1.5 rounded-(--btn-radius) border px-2 text-xs transition-colors duration-(--dur-fast)", value === m.id ? "border-accent bg-accent-soft text-fg" : "border-line text-muted hover:border-line-strong hover:text-fg")}
        >
          <svg viewBox="-8 -8 16 16" className="size-3" aria-hidden>
            <circle r="6.5" fill="var(--color-surface)" stroke="currentColor" strokeWidth="1.4" />
            {m.id === "raw" && <circle r="1.6" fill="currentColor" />}
            {m.id === "explored" && <path d="M-6.5 0a6.5 6.5 0 0 0 13 0Z" fill="currentColor" />}
            {m.id === "solid" && <circle r="6.5" fill="currentColor" />}
          </svg>
          {m.label}
        </button>
      ))}
    </div>
  );
}

/** Title and body that save when you leave them. */
function IdeaText({ idea, onSave }: { idea: Idea; onSave: (patch: Partial<Idea>) => void }) {
  const [title, setTitle] = useState(idea.title);
  const [body, setBody] = useState(idea.body);
  useEffect(() => {
    setTitle(idea.title);
    setBody(idea.body);
  }, [idea.id, idea.title, idea.body]);
  return (
    <div className="flex flex-col gap-2">
      <input
        className="w-full rounded-(--btn-radius) bg-transparent px-1 py-0.5 text-base font-semibold text-fg outline-none hover:bg-ink/4 focus:bg-ink/5"
        value={title}
        aria-label={t("Titre de l'idée")}
        onChange={(e) => setTitle(e.target.value)}
        onBlur={() => title.trim() && title.trim() !== idea.title && onSave({ title: title.trim() })}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      />
      <textarea
        className="field min-h-24 w-full resize-y rounded-(--btn-radius) border border-ink/8 px-2.5 py-2 text-sm text-fg placeholder:text-faint focus:border-accent focus:outline-none"
        value={body}
        placeholder={t("Développe : pour qui, quel problème, une première piste…")}
        aria-label={t("Développer l'idée")}
        onChange={(e) => setBody(e.target.value)}
        onBlur={() => body !== idea.body && onSave({ body })}
      />
    </div>
  );
}

/** The links of a node, with their reason, each removable. */
export function LinkList({ node, scene, onPick }: { node: SceneNode; scene: Scene; onPick: (key: string) => void }) {
  const actions = useHubActions();
  const mine = scene.edges.filter((e) => e.link && (e.a === node.key || e.b === node.key));
  if (!mine.length) return <p className="text-xs text-faint">{t("Reliée à rien pour l'instant.")}</p>;
  return (
    <ul className="flex flex-col">
      {mine.map((e) => {
        const other = scene.byKey.get(e.a === node.key ? e.b : e.a)!;
        return (
          <li key={e.key} className="group flex min-h-8 items-center gap-2 border-b border-line py-1 last:border-b-0">
            <MiniMark n={other} size={16} />
            <button type="button" onClick={() => onPick(other.key)} className="min-w-0 flex-1 text-left text-sm text-fg hover:text-accent-strong">
              <span className="block truncate">{other.label}</span>
              {e.link?.reason && (
                <span className="block truncate text-xs text-faint" title={e.link.reason}>
                  {e.link.origin === "suggested" ? t("Proposé par Artix : {r}", { r: e.link.reason }) : e.link.reason}
                </span>
              )}
            </button>
            <IconButton label={t("Retirer ce lien")} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => void actions.unlink(e.link!.id)}>
              <Unlink className="size-3.5" />
            </IconButton>
          </li>
        );
      })}
    </ul>
  );
}

function GroupSelect({ ideas, graph, value }: { ideas: Idea[]; graph: HubGraph; value: number | null }) {
  const actions = useHubActions();
  const [naming, setNaming] = useState<string | null>(null);
  const [ink, setInk] = useState<IdeaGroup["color"]>("teal");
  const ids = ideas.map((i) => i.id);
  if (naming !== null)
    return (
      <form
        className="flex flex-wrap items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          if (!naming.trim()) return;
          void actions.newGroup(naming.trim(), ink).then((g) => actions.group(ids, g.id)).then(() => setNaming(null), () => undefined);
        }}
      >
        <Input autoFocus className="h-7 w-40" value={naming} placeholder={t("Nom du groupe")} aria-label={t("Nom du groupe")} onChange={(e) => setNaming(e.target.value)} />
        <Select<IdeaGroup["color"]> size="sm" className="w-32" value={ink} onChange={setInk} label={t("Encre du groupe")} options={GROUP_INKS.map((g) => ({ value: g.id, label: g.label, icon: <span className="size-2.5 rounded-full" style={{ background: `var(--riso-${g.id})` }} /> }))} />
        <IconButton label={t("Créer le groupe")} type="submit">
          <Check className="size-4" />
        </IconButton>
        <IconButton label={t("Annuler")} onClick={() => setNaming(null)}>
          <X className="size-4" />
        </IconButton>
      </form>
    );
  const NEW = "__new";
  const NONE = "__none";
  return (
    <Select<string>
      size="sm"
      className="w-40"
      value={value === null ? NONE : String(value)}
      label={t("Groupe")}
      onChange={(v) => (v === NEW ? setNaming("") : void actions.group(ids, v === NONE ? null : Number(v)))}
      options={[
        { value: NONE, label: t("Aucun groupe") },
        ...graph.groups.map((g) => ({ value: String(g.id), label: g.name, icon: <span className="size-2.5 rounded-full" style={{ background: `var(--riso-${g.color})` }} /> })),
        { value: NEW, label: t("Nouveau groupe…"), icon: <FolderPlus className="size-3.5" /> },
      ]}
    />
  );
}

/** One idea, developed: everything the Lab offers, in the side panel. */
export function IdeaDetails({ idea, node, scene, graph, onPick, compact }: { idea: Idea; node: SceneNode; scene: Scene; graph: HubGraph; onPick: (key: string) => void; compact?: boolean }) {
  const actions = useHubActions();
  const qc = useQueryClient();
  const save = (patch: Partial<Idea>) => void actions.save({ ...idea, ...patch }).catch(() => undefined);
  const project = idea.projectId !== null ? graph.projects.find((p) => p.id === idea.projectId) : undefined;
  const [naming, setNaming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      <IdeaText idea={idea} onSave={save} />
      <div className="flex flex-wrap items-center gap-2">
        <Select<IdeaCategory> size="sm" className="w-36" value={idea.category} label={t("Catégorie")} onChange={(category) => save({ category })} options={CATEGORIES.map((c) => ({ value: c.id, label: c.label }))} />
        <Select<string> size="sm" className="w-36" value={idea.kind} label={t("Sorte de nœud")} onChange={(kind) => save({ kind: kind as Idea["kind"] })} options={NODE_TYPES.filter((n) => ["idea", "technology", "research", "objective", "resource"].includes(n.id)).map((n) => ({ value: n.id, label: typeLabel(n.id) }))} />
        <GroupSelect ideas={[idea]} graph={graph} value={idea.groupId} />
      </div>
      {idea.kind === "idea" && <MaturityControl value={idea.maturity} onChange={(maturity) => save({ maturity })} />}
      <section className="flex flex-col gap-1.5">
        <h3 className="text-xs text-faint">{t("Liens")}</h3>
        <LinkList node={node} scene={scene} onPick={onPick} />
        <LinkPicker from={node} scene={scene} />
      </section>
      {project ? (
        <Notice icon={<Rocket />} action={<Button size="sm" onClick={() => openProject(qc, project.id)}>{t("Ouvrir")}</Button>}>
          {t("Devenue le projet « {name} »", { name: project.name })}
        </Notice>
      ) : naming !== null ? (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            setBusy(true);
            void actions.promote(idea, naming.trim() || null).then(() => setNaming(null), () => undefined).finally(() => setBusy(false));
          }}
        >
          <Input autoFocus value={naming} placeholder={idea.title} aria-label={t("Nom du projet")} onChange={(e) => setNaming(e.target.value)} />
          <div className="flex gap-2">
            <Button type="submit" size="sm" busy={busy} icon={<Rocket className="size-3.5" />}>
              {t("Créer le projet")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setNaming(null)}>
              {t("Annuler")}
            </Button>
          </div>
          <p className="text-xs text-faint">{t("L'idée reste, reliée à son projet ; le journal du projet dira d'où il vient.")}</p>
        </form>
      ) : (
        <div className="flex items-center gap-2">
          <Button size="sm" icon={<Rocket className="size-3.5" />} onClick={() => setNaming("")}>
            {t("Transformer en projet")}
          </Button>
          {!compact && (
            <Button size="sm" variant="ghost" onClick={() => openInLab(idea.id)}>
              {t("Ouvrir dans le Lab")}
            </Button>
          )}
          <span className="flex-1" />
          <Menu label={t("Autres actions")}>
            <MenuItem danger icon={<Trash2 className="size-3.5" />} onSelect={() => void actions.remove(idea).catch(() => undefined)}>
              {t("Supprimer l'idée")}
            </MenuItem>
          </Menu>
        </div>
      )}
    </div>
  );
}

/** What the side panel shows for the current selection. */
export function NodePanel({ graph, scene, selected, suggestions, suggesting, onPick, onClear, onAccept, onRefuse }: { graph: HubGraph; scene: Scene; selected: string[]; suggestions: LinkSuggestion[]; suggesting: boolean; onPick: (key: string) => void; onClear: () => void; onAccept: (s: LinkSuggestion) => void; onRefuse: (s: LinkSuggestion) => void }) {
  const nodes = selected.map((k) => scene.byKey.get(k)).filter((n): n is SceneNode => !!n);
  if (nodes.length > 1) return <Several nodes={nodes} graph={graph} onClear={onClear} />;
  const n = nodes[0];
  if (!n) return <Suggestions scene={scene} suggestions={suggestions} suggesting={suggesting} onPick={onPick} onAccept={onAccept} onRefuse={onRefuse} />;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-2">
        <MiniMark n={n} />
        <span className="flex-1 text-xs text-faint">
          {typeLabel(n.type)}
          {n.category && n.type === "idea" ? ` · ${categoryLabel(n.category)}` : ""}
          {n.maturity && n.type === "idea" ? ` · ${maturityLabel(n.maturity)}` : ""}
        </span>
        <IconButton label={t("Fermer")} onClick={onClear}>
          <X className="size-4" />
        </IconButton>
      </div>
      {n.idea ? <IdeaDetails idea={n.idea} node={n} scene={scene} graph={graph} onPick={onPick} /> : <OtherNode n={n} scene={scene} onPick={onPick} />}
    </div>
  );
}

function OtherNode({ n, scene, onPick }: { n: SceneNode; scene: Scene; onPick: (key: string) => void }) {
  const qc = useQueryClient();
  return (
    <div className="flex flex-col gap-4">
      {n.type === "project" && <Cover seed={n.key} value={n.cover} className="h-24 w-full" />}
      <div>
        <p className="text-base font-semibold text-fg">{n.label}</p>
        {n.type === "project" && n.stage && <p className="text-xs text-muted">{stageLabel(n.stage as never)}</p>}
        {n.body && <p className="mt-1 text-sm text-muted">{n.body}</p>}
      </div>
      <section className="flex flex-col gap-1.5">
        <h3 className="text-xs text-faint">{t("Liens")}</h3>
        <LinkList node={n} scene={scene} onPick={onPick} />
        <LinkPicker from={n} scene={scene} />
      </section>
      <div>
        {n.type === "project" && (
          <Button size="sm" icon={<ExternalLink className="size-3.5" />} onClick={() => openProject(qc, Number(n.ref.id))}>
            {t("Ouvrir l'espace du projet")}
          </Button>
        )}
        {n.type === "note" && (
          <Button size="sm" icon={<InboxIcon className="size-3.5" />} onClick={() => useUi.getState().openInbox({ view: "all", focus: Number(n.ref.id) })}>
            {t("Voir la capture")}
          </Button>
        )}
        {n.type === "skill" && (
          <Button size="sm" icon={<Network className="size-3.5" />} onClick={() => useUi.getState().setPage("skilltree")}>
            {t("Voir le Skill Tree")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Several nodes: Idea Fusion and groups. */
function Several({ nodes, graph, onClear }: { nodes: SceneNode[]; graph: HubGraph; onClear: () => void }) {
  const actions = useHubActions();
  const ideas = nodes.map((n) => n.idea).filter((i): i is Idea => !!i);
  const free = ideas.filter((i) => i.projectId === null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const reason = free.length < 2 ? t("Choisis au moins deux idées qui ne sont pas encore des projets") : !name.trim() ? t("Donne un nom au projet") : null;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-2">
        <span className="flex-1 text-sm font-semibold text-fg">{t("{n} éléments choisis", { n: nodes.length })}</span>
        <IconButton label={t("Tout désélectionner")} onClick={onClear}>
          <X className="size-4" />
        </IconButton>
      </div>
      <ul className="flex flex-col">
        {nodes.map((n) => (
          <li key={n.key} className="flex min-h-7 items-center gap-2 text-sm">
            <MiniMark n={n} size={16} />
            <span className="truncate">{n.label}</span>
          </li>
        ))}
      </ul>
      {ideas.length > 0 && (
        <section className="flex flex-col gap-1.5">
          <h3 className="text-xs text-faint">{t("Groupe")}</h3>
          <GroupSelect ideas={ideas} graph={graph} value={ideas.every((i) => i.groupId === ideas[0].groupId) ? ideas[0].groupId : null} />
        </section>
      )}
      <form
        className="flex flex-col gap-2 border-t border-line pt-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (reason) return;
          setBusy(true);
          void actions.merge(free.map((i) => i.id), name.trim()).then(() => onClear(), () => undefined).finally(() => setBusy(false));
        }}
      >
        <h3 className="flex items-center gap-1.5 text-sm font-semibold text-fg">
          <GitMerge className="size-3.5 text-faint" /> {t("Fusionner en projet")}
        </h3>
        <Input value={name} placeholder={t("Nom du nouveau projet")} aria-label={t("Nom du nouveau projet")} onChange={(e) => setName(e.target.value)} />
        <Button type="submit" size="sm" busy={busy} disabled={!!reason} disabledReason={reason}>
          {t("Fusionner {n} idées", { n: free.length })}
        </Button>
        <p className="text-xs text-faint">{t("Les idées restent, reliées au projet ; leurs textes deviennent sa description.")}</p>
      </form>
    </div>
  );
}

/** Artix's pending suggestions, or how to use the panel when nothing is selected. */
function Suggestions({ scene, suggestions, suggesting, onPick, onAccept, onRefuse }: { scene: Scene; suggestions: LinkSuggestion[]; suggesting: boolean; onPick: (key: string) => void; onAccept: (s: LinkSuggestion) => void; onRefuse: (s: LinkSuggestion) => void }) {
  if (suggesting)
    return (
      <p className="flex items-center gap-2 text-sm text-muted">
        <Spinner /> {t("Artix lit tes idées…")}
      </p>
    );
  const shown = suggestions.filter((s) => scene.byKey.has(nodeKey(s.a)) && scene.byKey.has(nodeKey(s.b)));
  if (!shown.length)
    return (
      <div className="flex flex-col gap-2 text-sm text-muted">
        <p className="flex items-center gap-2 font-semibold text-fg">
          <CircleDot className="size-4 text-faint" /> {t("Choisis un nœud")}
        </p>
        <p>{t("Clique un nœud pour le développer, Maj+clic ou un rectangle (Maj+glisser) pour en prendre plusieurs.")}</p>
        <p>{t("Pour relier, tire depuis la poignée bleue d'un nœud choisi, ou appuie sur L.")}</p>
      </div>
    );
  return (
    <div className="flex flex-col gap-3">
      <p className="flex items-center gap-2 text-sm font-semibold text-fg">
        <Link2 className="size-4 text-faint" /> {t("Suggestions d'Artix")}
        <span className="font-normal text-faint">{shown.length}</span>
      </p>
      <p className="text-xs text-faint">{t("En pointillés sur la carte. Rien n'est relié tant que tu n'acceptes pas.")}</p>
      <ul className="flex flex-col">
        {shown.map((s) => {
          const a = scene.byKey.get(nodeKey(s.a))!;
          const b = scene.byKey.get(nodeKey(s.b))!;
          return (
            <li key={`${a.key}|${b.key}`} className="flex flex-col gap-1.5 border-b border-line py-2.5 last:border-b-0">
              <p className="text-sm">
                <button type="button" className="text-fg hover:text-accent-strong" onClick={() => onPick(a.key)}>{a.label}</button>
                <span className="text-faint"> — </span>
                <button type="button" className="text-fg hover:text-accent-strong" onClick={() => onPick(b.key)}>{b.label}</button>
              </p>
              {s.reason && <p className="text-xs text-muted">{s.reason}</p>}
              <div className="flex gap-1.5">
                <Button size="sm" icon={<Check className="size-3.5" />} onClick={() => onAccept(s)}>
                  {t("Accepter")}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => onRefuse(s)}>
                  {t("Refuser")}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}


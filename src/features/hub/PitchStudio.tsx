// Pitch Studio: the 30-second pitch (words and spoken time counted as it is typed), the
// detailed pitch told in order (problem → perspectives), a rehearsal mode (timer and
// prompter), Artix's critique on what is written, the checklist before presenting, the
// dossier export (Markdown, PDF) and what to prepare for the Epitech Innovation intranet,
// which TekBoard only links to: nothing is read from it nor sent to it.
import { ExternalLink, FileText, Download, Mic, Pause, Play, RotateCcw, Sparkles } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Detail, Hint } from "../../components/lite";
import { Modal } from "../../components/Modal";
import { Button, cn, IconButton, Input, Notice, Section } from "../../components/ui";
import { api, asAppError, type HubFacts, type HubItem, type HubProject } from "../../lib/api";
import { CHECKLIST, checklistDone, critiquePrompt, innovationChecklist, innovationDone, innovationLinkProblem, list, PITCH_SECTIONS, pitchStats, text, type PitchStats } from "../../lib/hub";
import { plural, t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { FieldEditor, fieldValue, useExport } from "./parts";

export default function PitchStudio({ project: p, items, facts, onSave }: { project: HubProject; items: HubItem[]; facts: HubFacts; onSave: (patch: Partial<HubProject>) => void }) {
  const owner = p.role === "owner";
  const [rehearsing, setRehearsing] = useState(false);
  const exportAs = useExport(p, items, facts);
  const setField = (key: string, isList: boolean | undefined, v: string) => onSave({ fields: { ...p.fields, [key]: fieldValue(isList, v) } });
  const hasPitch = !!text(p, "pitch30") || PITCH_SECTIONS.some((s) => text(p, s.key));
  return (
    <div className="grid max-w-6xl grid-cols-1 gap-x-12 gap-y-10 @4xl:grid-cols-[minmax(0,1fr)_300px]">
      <div className="flex min-w-0 flex-col gap-10">
        <ThirtySeconds value={text(p, "pitch30")} disabled={!owner} onSave={(v) => setField("pitch30", false, v)} />
        <section className="flex flex-col gap-4">
          <div>
            <h2 className="text-sm font-medium">{t("Pitch détaillé")}</h2>
            <Hint>{t("Dans l'ordre où tu le racontes. Problème, solution et technologies sont ceux du projet.")}</Hint>
          </div>
          {PITCH_SECTIONS.map((s, i) => (
            <FieldEditor key={s.key} label={`${i + 1}. ${s.label}`} hint={s.hint} list={s.list} value={s.list ? list(p, s.key).join(", ") : text(p, s.key)} disabled={!owner} onSave={(v) => setField(s.key, s.list, v)} />
          ))}
        </section>
      </div>
      <aside className="flex flex-col gap-8">
        <div className="flex flex-col gap-2">
          <Button variant="primary" icon={<Mic className="size-4" />} disabled={!hasPitch} disabledReason={t("Écris d'abord ton pitch")} onClick={() => setRehearsing(true)}>
            {t("Répéter")}
          </Button>
          <Button icon={<Sparkles className="size-3.5" />} disabled={!hasPitch} disabledReason={t("Écris d'abord ton pitch")} onClick={() => useUi.getState().openAssistant({ text: critiquePrompt(p, items) })}>
            {t("Critique d'Artix")}
          </Button>
          <Detail>
            <p className="text-xs text-faint">{t("Artix ne reçoit que ce que tu as écrit ici et tes jalons, avec la consigne de ne rien inventer.")}</p>
          </Detail>
        </div>
        <Checklist project={p} items={items} onSave={onSave} />
        <Section title={t("Dossier")}>
          <div className="flex flex-wrap gap-2 pt-2">
            <Button size="sm" variant="ghost" icon={<Download className="size-3.5" />} onClick={() => exportAs("md")}>
              Markdown
            </Button>
            <Button size="sm" variant="ghost" icon={<FileText className="size-3.5" />} onClick={() => exportAs("pdf")}>
              PDF
            </Button>
          </div>
          <Hint className="mt-1.5">{t("Tout ce que tu as écrit sur le projet, sections vides laissées de côté.")}</Hint>
        </Section>
        <Innovation project={p} items={items} onSave={onSave} />
      </aside>
      {rehearsing && <Rehearsal project={p} onClose={() => setRehearsing(false)} />}
    </div>
  );
}

const fitText = (s: PitchStats) =>
  s.fit === "empty" ? t("Vise 60 à 80 mots : c'est ce qui se dit en 30 secondes.") : s.fit === "short" ? t("Un peu court : il te reste du temps pour un exemple.") : s.fit === "ok" ? t("Bonne longueur pour 30 secondes.") : t("Trop long pour 30 secondes : retire environ {n} mots.", { n: s.words - 85 });

/** The 30-second pitch, counted while it is typed. */
function ThirtySeconds({ value, disabled, onSave }: { value: string; disabled: boolean; onSave: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const s = pitchStats(v);
  return (
    <section className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline gap-x-3">
        <h2 className="text-sm font-medium">{t("Pitch de 30 secondes")}</h2>
        <span className="text-xs text-muted tabular-nums">
          {plural(s.words, "{n} mot", "{n} mots")} · {t("environ {s} s à l'oral", { s: s.seconds })}
        </span>
      </div>
      <textarea
        rows={6}
        disabled={disabled}
        value={v}
        aria-label={t("Pitch de 30 secondes")}
        placeholder={t("Pour qui, quel problème, ta réponse, ce qui la rend différente, et ce que tu demandes.")}
        onChange={(e) => setV(e.target.value)}
        onBlur={() => v !== value && onSave(v)}
        className="field w-full resize-y rounded-(--btn-radius) border border-line bg-transparent p-3 text-lg leading-relaxed text-fg disabled:opacity-70"
      />
      {/* Where the spoken time lands against 30 s: a position, not a score. */}
      <div className="flex items-center gap-3" aria-hidden>
        <span className="relative h-1 flex-1 rounded-full bg-ink/8">
          <span className="absolute inset-y-0 left-[44%] w-[33%] rounded-full bg-ink/12" />
          {s.words > 0 && <span className={cn("absolute -top-1 size-3 -translate-x-1/2 rounded-full border-2 border-surface", s.fit === "long" ? "bg-warn" : s.fit === "ok" ? "bg-ok" : "bg-accent")} style={{ left: `${Math.min(100, (s.seconds / 45) * 100)}%` }} />}
        </span>
        <span className="w-10 text-right text-2xs text-faint tabular-nums">45 s</span>
      </div>
      <p className={cn("text-xs", s.fit === "long" ? "text-warn" : "text-muted")}>{fitText(s)}</p>
    </section>
  );
}

function Checklist({ project: p, items, onSave }: { project: HubProject; items: HubItem[]; onSave: (patch: Partial<HubProject>) => void }) {
  const owner = p.role === "owner";
  const done = checklistDone(p, items);
  const ticked = list(p, "checklist");
  const toggle = (id: string) => onSave({ fields: { ...p.fields, checklist: ticked.includes(id) ? ticked.filter((x) => x !== id) : [...ticked, id] } });
  return (
    <Section title={t("Avant de présenter")} meta={`${done.size}/${CHECKLIST.length}`}>
      <ul className="pt-2">
        {CHECKLIST.map((c) => {
          const seen = done.has(c.id) && !ticked.includes(c.id);
          return (
            <li key={c.id}>
              <label className="flex min-h-8 items-center gap-2.5 text-sm" title={seen ? t("Vu dans le projet") : undefined}>
                <input type="checkbox" className="accent-(--color-accent)" checked={done.has(c.id)} disabled={!owner || seen} onChange={() => toggle(c.id)} />
                <span className={cn(done.has(c.id) && "text-muted")}>{c.label}</span>
              </label>
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

/** The project's page on the Epitech Innovation intranet: a link, and what to have ready. No sync. */
function Innovation({ project: p, items, onSave }: { project: HubProject; items: HubItem[]; onSave: (patch: Partial<HubProject>) => void }) {
  const toast = useUi((s) => s.toast);
  const owner = p.role === "owner";
  const saved = text(p, "innovationUrl");
  const [url, setUrl] = useState(saved);
  useEffect(() => setUrl(saved), [saved]);
  const problem = innovationLinkProblem(url);
  const checks = innovationChecklist(p, items);
  const done = innovationDone(p, items);
  const ticked = list(p, "innovationChecklist");
  const toggle = (id: string) => onSave({ fields: { ...p.fields, innovationChecklist: ticked.includes(id) ? ticked.filter((x) => x !== id) : [...ticked, id] } });
  return (
    <Section title={t("Intranet Innovation")} meta={`${done.size}/${checks.length}`}>
      <div className="flex flex-col gap-1 pt-2">
        <span className="text-xs text-muted">{t("Page du projet sur innovation.epitech.eu")}</span>
        <span className="flex items-center gap-1.5">
          <Input className="h-8 min-w-0 flex-1" disabled={!owner} placeholder="https://innovation.epitech.eu/project/…" value={url} aria-invalid={!!problem} onChange={(e) => setUrl(e.target.value)} onBlur={() => !problem && url.trim() !== saved && onSave({ fields: { ...p.fields, innovationUrl: url.trim() } })} aria-label={t("Lien vers la page Innovation du projet")} />
          {saved && (
            <IconButton label={t("Ouvrir dans le navigateur")} onClick={() => void api.hubOpenInnovation(p.id).catch((e) => toast({ kind: "error", title: t("Lien non ouvert"), detail: asAppError(e).message }))}>
              <ExternalLink className="size-3.5" />
            </IconButton>
          )}
        </span>
        {problem && <p className="text-xs text-danger">{problem}</p>}
      </div>
      <ul className="pt-3">
        {checks.map((c) => (
          <li key={c.id}>
            <label className="flex min-h-8 items-start gap-2.5 py-1 text-sm" title={c.seen ? t("Vu dans le projet") : undefined}>
              <input type="checkbox" className="mt-1 accent-(--color-accent)" checked={done.has(c.id)} disabled={!owner || c.seen === true} onChange={() => toggle(c.id)} />
              <span className="flex flex-col">
                <span className={cn(done.has(c.id) && "text-muted")}>{c.label}</span>
                <Detail>
                  <span className="text-xs text-faint">{c.hint}</span>
                </Detail>
              </span>
            </label>
          </li>
        ))}
      </ul>
      <Notice tone="info" className="mt-3">
        {t("TekBoard ne se connecte pas à l'intranet Innovation : rien n'y est lu ni envoyé. Cette liste reprend ce qu'il demande à la création d'un projet (novembre 2026) ; l'intranet reste la référence.")}
      </Notice>
    </Section>
  );
}

const clock = (ms: number) => {
  const s = Math.floor(ms / 1000);
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
};

/** Rehearsal: a timer, and the text as a prompter that follows the expected speaking pace. */
function Rehearsal({ project: p, onClose }: { project: HubProject; onClose: () => void }) {
  const short = text(p, "pitch30");
  const long = PITCH_SECTIONS.map((s) => [s.label, s.list ? list(p, s.key).join(", ") : text(p, s.key)] as const).filter(([, v]) => v);
  const [which, setWhich] = useState<"short" | "long">(short ? "short" : "long");
  const [elapsed, setElapsed] = useState(0);
  const [running, setRunning] = useState(false);
  const [follow, setFollow] = useState(true);
  const start = useRef(0);
  const box = useRef<HTMLDivElement>(null);
  const words = pitchStats(which === "short" ? short : long.map(([, v]) => v).join(" "));
  const target = which === "short" ? 30 : Math.max(60, words.seconds);
  useEffect(() => {
    if (!running) return;
    start.current = performance.now() - elapsed;
    let id = 0;
    const tick = () => {
      const e = performance.now() - start.current;
      setElapsed(e);
      const el = box.current;
      if (el && follow && words.seconds > 0) el.scrollTop = Math.min(1, e / 1000 / words.seconds) * (el.scrollHeight - el.clientHeight);
      id = requestAnimationFrame(tick);
    };
    id = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(id);
  }, [running]); // eslint-disable-line react-hooks/exhaustive-deps
  const reset = () => {
    setRunning(false);
    setElapsed(0);
    if (box.current) box.current.scrollTop = 0;
  };
  const over = elapsed / 1000 > target;
  return (
    <Modal
      open
      onClose={onClose}
      title={t("Répétition · {n}", { n: p.name })}
      description={t("Espace pour lancer ou mettre en pause. Le texte défile à environ 150 mots par minute.")}
      width="w-[min(960px,94vw)]"
      place="top"
      footer={
        <div className="flex w-full flex-wrap items-center gap-3">
          {short && long.length > 0 && (
            <div role="radiogroup" aria-label={t("Texte")} className="flex gap-1">
              {([["short", t("30 secondes")], ["long", t("Détaillé")]] as const).map(([k, label]) => (
                <button key={k} type="button" role="radio" aria-checked={which === k} onClick={() => (setWhich(k), reset())} className={cn("h-7 rounded-(--btn-radius) px-2.5 text-xs", which === k ? "bg-ink/7 font-medium text-fg" : "text-muted hover:text-fg")}>
                  {label}
                </button>
              ))}
            </div>
          )}
          <label className="flex items-center gap-2 text-xs text-muted">
            <input type="checkbox" className="accent-(--color-accent)" checked={follow} onChange={(e) => setFollow(e.target.checked)} />
            {t("Faire défiler")}
          </label>
          <span className="flex-1" />
          <span className={cn("font-mono text-2xl tabular-nums", over ? "text-warn" : "text-fg")} aria-live="off">
            {clock(elapsed)}
          </span>
          <span className="text-xs text-faint tabular-nums">/ {clock(target * 1000)}</span>
          <IconButton label={t("Recommencer")} onClick={reset}>
            <RotateCcw className="size-4" />
          </IconButton>
          <Button variant="primary" icon={running ? <Pause className="size-4" /> : <Play className="size-4" />} onClick={() => setRunning(!running)}>
            {running ? t("Pause") : elapsed > 0 ? t("Reprendre") : t("Lancer")}
          </Button>
        </div>
      }
    >
      <div
        ref={box}
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === " ") {
            e.preventDefault();
            setRunning(!running);
          }
        }}
        className="max-h-[52vh] overflow-y-auto py-2 outline-none"
      >
        {which === "short" ? (
          <p className="text-3xl leading-snug text-fg">{short}</p>
        ) : (
          <div className="flex flex-col gap-6">
            {long.map(([label, v]) => (
              <section key={label}>
                <h3 className="text-xs text-muted">{label}</h3>
                <p className="text-2xl leading-snug whitespace-pre-wrap text-fg">{v}</p>
              </section>
            ))}
          </div>
        )}
        <div className="h-[40vh]" aria-hidden />
      </div>
    </Modal>
  );
}

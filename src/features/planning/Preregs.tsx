// Planning › Préinscriptions and Journal (private alpha `my-write`): the requests TekBoard watches,
// their state and last result, and the local journal of every write to MY Epitech (redacted,
// 90 days). Cancelling a request or withdrawing its automatic consent takes one click; a seat
// that frees up without consent is confirmed through the usual preview.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Ban, BellRing, CalendarX2, ChevronDown, ChevronUp, CircleAlert, CircleCheck, Clock, History, ListChecks, LoaderCircle, TriangleAlert, Users, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { Button, cn, Dot, EmptyState, ErrorNote, IconButton, Notice, Section, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type MyPrereg, type MyPreregStatus, type MyWriteOutcome, type MyWritePreview, type PreregState } from "../../lib/api";
import { closesText, journalOutcome, preregMeta, preregResult, PREREG_ACTIVE, relative, type Tone } from "../../lib/activities";
import { useNow } from "../../lib/hooks";
import { t } from "../../lib/i18n";
import { whenLabel } from "../../lib/mywrite";
import { useUi } from "../../lib/store";
import { WriteDialog } from "../myepitech/WriteDialog";

const ICON: Record<PreregState, LucideIcon> = {
  waiting: Clock,
  available: BellRing,
  registering: LoaderCircle,
  registered: CircleCheck,
  full: Users,
  expired: CalendarX2,
  failed: CircleAlert,
  cancelled: Ban,
};
const INK: Record<Tone, string> = {
  neutral: "text-muted",
  accent: "text-accent-strong",
  ok: "text-ok",
  warn: "text-warn",
  danger: "text-danger",
  info: "text-info",
};

function PreregStateMark({ state }: { state: PreregState }) {
  const m = preregMeta(state);
  const Icon = ICON[state];
  return (
    <span className={cn("inline-flex items-center gap-1.5 text-xs whitespace-nowrap", INK[m.tone])}>
      <Icon aria-hidden className="size-3.5 shrink-0" />
      {m.label}
    </span>
  );
}

export function PreregView({ status, loading, error }: { status: MyPreregStatus | undefined; loading: boolean; error: unknown }) {
  const qc = useQueryClient();
  const now = useNow(15_000).getTime();
  const toast = useUi((s) => s.toast);
  const [preview, setPreview] = useState<MyWritePreview | null>(null);
  const [outcome, setOutcome] = useState<MyWriteOutcome | null>(null);
  const refresh = () => void qc.invalidateQueries({ queryKey: ["my-prereg"] });
  const fail = (title: string) => (e: unknown) => toast({ kind: "error", title, detail: asAppError(e).message });
  const cancel = useMutation({
    mutationFn: (id: number) => api.myPreregCancel(id),
    onSuccess: refresh,
    onError: fail(t("Demande non annulée")),
  });
  const revoke = useMutation({
    mutationFn: (id: number) => api.myPreregRevoke(id),
    onSuccess: refresh,
    onError: fail(t("Consentement non retiré")),
  });
  const move = useMutation({
    mutationFn: ({ id, up }: { id: number; up: boolean }) => api.myPreregMove(id, up),
    onSuccess: refresh,
  });
  // A seat freed up: the usual preview, on the first wanted slot that is open (slots read again).
  const confirm = useMutation({
    mutationFn: async (p: MyPrereg) => {
      if (!p.slotIds.length) return api.myWritePrepare("register", p.eventId, null);
      const slots = await api.myActivitySlots(p.eventId);
      const slot = p.slotIds.map((id) => slots.slots.find((s) => s.id === id)).find((s) => s?.open);
      if (!slot)
        throw {
          code: "my_prereg_full",
          message: t("Aucun de tes créneaux n'est libre en ce moment."),
        };
      return api.myWritePrepare("register", p.eventId, slot.id);
    },
    onSuccess: (p) => {
      setOutcome(null);
      setPreview(p);
    },
    onError: fail(t("Inscription non préparée")),
  });
  const close = () => {
    if (preview && !outcome) void api.myWriteCancel(preview.nonce).catch(() => undefined);
    setPreview(null);
    setOutcome(null);
    refresh();
  };

  if (loading)
    return (
      <p className="flex items-center gap-2 py-8 text-sm text-muted">
        <Spinner /> {t("Lecture des préinscriptions…")}
      </p>
    );
  if (error || !status) return <ErrorNote title={t("Préinscriptions illisibles")}>{error ? asAppError(error).message : t("Pas de réponse.")}</ErrorNote>;
  const active = status.items.filter((p) => PREREG_ACTIVE.includes(p.state));
  const done = status.items.filter((p) => !PREREG_ACTIVE.includes(p.state));
  const autoUnarmed = active.some((p) => p.auto) && !status.armed;

  return (
    <>
      {!status.connected ? (
        <Notice
          tone="warn"
          icon={<TriangleAlert className="size-4" />}
          action={
            <Button size="sm" onClick={() => void api.myConnect()}>
              {t("Se reconnecter")}
            </Button>
          }
        >
          <strong>{t("Session MY Epitech expirée.")}</strong> {t("Tes préinscriptions ne pourront pas s'exécuter tant que tu n'es pas reconnecté. Rien ne s'exécute non plus quand TekBoard est fermé.")}
        </Notice>
      ) : !status.enabled ? (
        <Notice tone="info">{t("Les actions MY sont désactivées : rien ne s'exécute. Active-les depuis la liste des séances.")}</Notice>
      ) : (
        active.length > 0 && (
          <p className="text-sm text-muted">
            {t("TekBoard regarde toutes les 2 à 5 minutes, seulement quand il est ouvert.")}{" "}
            {status.nextAt && (
              <span className="text-faint">
                {t("Prochain passage {when}.", {
                  when: relative(status.nextAt, now),
                })}
              </span>
            )}
            {autoUnarmed && <span className="mt-1 block text-warn">{t("Envoi réel non armé : les demandes automatiques te préviennent seulement.")}</span>}
          </p>
        )
      )}

      {status.items.length === 0 ? (
        <EmptyState icon={<ListChecks className="size-5" />} title={t("Aucune préinscription")}>
          {t("Sur une séance complète ou à créneaux, « Préinscrire » demande à TekBoard de guetter une place.")}
        </EmptyState>
      ) : (
        <>
          <Section
            title={t("En cours")}
            meta={t("{n} sur {max}", {
              n: active.length,
              max: status.maxActive,
            })}
          >
            {active.length === 0 ? (
              <p className="py-3 text-sm text-muted">{t("Rien à guetter.")}</p>
            ) : (
              <ul>
                {active.map((p, i) => (
                  <PreregRow
                    key={p.id}
                    p={p}
                    now={now}
                    offline={!status.connected}
                    first={i === 0}
                    last={i === active.length - 1}
                    busy={confirm.isPending && confirm.variables?.id === p.id}
                    onConfirm={() => confirm.mutate(p)}
                    onCancel={() => cancel.mutate(p.id)}
                    onRevoke={() => revoke.mutate(p.id)}
                    onMove={(up) => move.mutate({ id: p.id, up })}
                  />
                ))}
              </ul>
            )}
          </Section>
          {done.length > 0 && (
            <Section title={t("Terminées")} meta={t("gardées 90 jours")}>
              <ul>
                {done.map((p) => (
                  <PreregRow key={p.id} p={p} now={now} />
                ))}
              </ul>
            </Section>
          )}
        </>
      )}
      {preview && <WriteDialog preview={preview} outcome={outcome} onOutcome={setOutcome} onClose={close} />}
    </>
  );
}

function PreregRow({
  p,
  now,
  offline,
  first,
  last,
  busy,
  onConfirm,
  onCancel,
  onRevoke,
  onMove,
}: {
  p: MyPrereg;
  now: number;
  offline?: boolean;
  first?: boolean;
  last?: boolean;
  busy?: boolean;
  onConfirm?: () => void;
  onCancel?: () => void;
  onRevoke?: () => void;
  onMove?: (up: boolean) => void;
}) {
  const active = PREREG_ACTIVE.includes(p.state);
  const result = preregResult(p);
  const when = p.state === "registered" || !active ? (p.updatedAt ? relative(p.updatedAt, now) : null) : p.lastTryAt ? t("vu {when}", { when: relative(p.lastTryAt, now) }) : null;
  return (
    <li className="grid grid-cols-[148px_minmax(0,1fr)_auto] items-start gap-x-4 border-b border-ink/6 py-3 last:border-b-0">
      <span className="pt-0.5">
        <PreregStateMark state={p.state} />
      </span>
      <span className="min-w-0">
        <span className="flex min-w-0 items-baseline gap-2">
          <span className="truncate text-sm text-fg">{p.title}</span>
          {p.module && <Tag>{p.module}</Tag>}
        </span>
        <span className="mt-0.5 block text-xs text-muted">
          {whenLabel(p.start, p.end)}
          {p.slotIds.length > 0 && <> · {p.slotIds.length === 1 ? t("1 créneau voulu") : t("{n} créneaux voulus", { n: p.slotIds.length })}</>}
          {" · "}
          <span title={p.consentAt ? t("Consentement donné le {d}", { d: closesText(p.consentAt) }) : undefined}>{p.auto ? t("Automatique") : t("Sur confirmation")}</span>
          {active && <> · {t("ferme {when}", { when: closesText(p.closesAt) })}</>}
        </span>
        {(result || when) && (
          <span className="mt-1 block text-xs text-faint">
            {result}
            {result && when && " · "}
            {when}
          </span>
        )}
      </span>
      <span className="flex items-center justify-end gap-1">
        {p.state === "available" && onConfirm && (
          <Button size="sm" busy={busy} disabled={offline} disabledReason={t("Reconnecte-toi à MY Epitech d'abord")} onClick={onConfirm}>
            {t("S'inscrire…")}
          </Button>
        )}
        {active && p.auto && onRevoke && (
          <Button size="sm" variant="ghost" onClick={onRevoke} title={t("TekBoard te préviendra seulement, sans t'inscrire")}>
            {t("Retirer l'automatique")}
          </Button>
        )}
        {active && onCancel && (
          <Button size="sm" variant="ghost" onClick={onCancel}>
            {t("Annuler")}
          </Button>
        )}
        {active && onMove && (
          <span className="flex flex-col">
            <IconButton label={t("Priorité plus haute")} disabled={first} onClick={() => onMove(true)} className="h-4">
              <ChevronUp className="size-3.5" />
            </IconButton>
            <IconButton label={t("Priorité plus basse")} disabled={last} onClick={() => onMove(false)} className="h-4">
              <ChevronDown className="size-3.5" />
            </IconButton>
          </span>
        )}
      </span>
    </li>
  );
}

export function JournalView() {
  const qc = useQueryClient();
  const now = useNow(30_000).getTime();
  const q = useQuery({
    queryKey: ["my-write-journal"],
    queryFn: api.myWriteJournal,
  });
  const clear = useMutation({
    mutationFn: api.myWriteJournalClear,
    onSuccess: () => qc.invalidateQueries({ queryKey: ["my-write-journal"] }),
  });
  const items = q.data ?? [];
  return (
    <Section
      title={t("Journal des écritures")}
      meta={t("sur cet ordinateur, 90 jours, sans jeton")}
      action={
        items.length > 0 && (
          <Button size="sm" variant="ghost" busy={clear.isPending} onClick={() => clear.mutate()}>
            {t("Vider")}
          </Button>
        )
      }
    >
      {q.isPending ? (
        <p className="flex items-center gap-2 py-6 text-sm text-muted">
          <Spinner /> {t("Lecture du journal…")}
        </p>
      ) : q.error ? (
        <div className="pt-3">
          <ErrorNote>{asAppError(q.error).message}</ErrorNote>
        </div>
      ) : items.length === 0 ? (
        <EmptyState icon={<History className="size-5" />} title={t("Aucune écriture")}>
          {t("Chaque inscription, désinscription ou essai à blanc vers MY Epitech s'inscrit ici.")}
        </EmptyState>
      ) : (
        <ul>
          {items.map((e) => {
            const o = journalOutcome(e.outcome);
            return (
              <li key={e.id} className="grid grid-cols-[112px_minmax(0,1fr)_auto] items-start gap-x-4 border-b border-ink/6 py-2.5 last:border-b-0">
                <span className="text-xs text-muted tabular-nums" title={new Date(e.at * 1000).toLocaleString()}>
                  {relative(e.at, now)}
                </span>
                <span className="min-w-0">
                  <span className="block truncate text-sm text-fg">{e.title || `#${e.eventId}`}</span>
                  <span className="selectable mt-0.5 block truncate font-mono text-2xs text-faint">
                    {e.method} {e.route}
                    {e.status !== null && ` → ${e.status}`}
                  </span>
                  {e.detail && <span className="mt-0.5 block truncate text-xs text-muted">{e.detail}</span>}
                </span>
                <span className="flex flex-col items-end gap-0.5">
                  <Dot tone={o.tone} ink title={o.title}>
                    {o.label}
                  </Dot>
                  <span className="text-2xs text-faint">{e.origin === "auto" ? t("Automatique") : t("À la main")}</span>
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </Section>
  );
}

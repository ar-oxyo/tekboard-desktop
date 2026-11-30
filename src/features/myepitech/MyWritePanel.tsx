// Private alpha (Rust feature `my-write`): register to, or leave, one MY Epitech session.
// Shown only when the backend has the commands. Off by default, dry run by default, every action
// previewed then confirmed in a dialog, then read back on the site. See docs/alpha/MY-WRITE.md.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarCheck, FlaskConical, TriangleAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { CodeView } from "../../components/DiffView";
import { Hint, useLite } from "../../components/lite";
import { Modal } from "../../components/Modal";
import { Badge, Button, Dot, EmptyState, ErrorNote, Notice, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type MyWriteAction, type MyWriteEvent, type MyWriteOutcome, type MyWritePreview } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { plural, t } from "../../lib/i18n";
import { actionFor, actionLabel, noteText, outcomeText, requestText, seatsLabel, secondsLeft, stateLabel, whenLabel } from "../../lib/mywrite";
import { useUi } from "../../lib/store";

export const MY_WRITE_STATUS = ["my-write-status"] as const;
const EVENTS = ["my-write-events"] as const;

/** The backend's write status, or nothing in a normal build (the command does not exist there). */
export function useMyWrite() {
  // Polled (a changed MY session disarms the real send) only once the command answered: in a
  // build without the feature it fails once and is not called again.
  return useQuery({ queryKey: MY_WRITE_STATUS, queryFn: api.myWriteStatus, retry: false, staleTime: 0, refetchInterval: (q) => (q.state.data ? 5000 : false) });
}

export function MyWritePanel() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const lite = useLite();
  const status = useMyWrite();
  const s = status.data;
  const events = useQuery({ queryKey: EVENTS, queryFn: api.myWriteEvents, enabled: !!s?.enabled, staleTime: 0 });
  const [preview, setPreview] = useState<MyWritePreview | null>(null);
  const [outcome, setOutcome] = useState<MyWriteOutcome | null>(null);
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: MY_WRITE_STATUS });
    void qc.invalidateQueries({ queryKey: EVENTS });
  };
  const toggle = useMutation({
    mutationFn: (on: boolean) => api.myWriteSetEnabled(on),
    onSuccess: refresh,
    onError: (e) => toast({ kind: "error", title: t("Réglage non changé"), detail: asAppError(e).message }),
  });
  const arm = useMutation({
    mutationFn: (on: boolean) => api.myWriteArm(on),
    onSuccess: refresh,
    onError: (e) => toast({ kind: "error", title: t("Envoi réel non armé"), detail: asAppError(e).message }),
  });
  const prepare = useMutation({
    mutationFn: ({ action, id }: { action: MyWriteAction; id: number }) => api.myWritePrepare(action, id),
    onSuccess: (p) => {
      setOutcome(null);
      setPreview(p);
    },
    onError: (e) => toast({ kind: "error", title: t("Action non préparée"), detail: asAppError(e).message }),
  });
  const close = () => {
    if (preview && !outcome) void api.myWriteCancel(preview.nonce).catch(() => undefined);
    setPreview(null);
    setOutcome(null);
  };

  if (!s) return status.isPending ? <div className="flex justify-center p-8"><Spinner /></div> : null;

  return (
    <div className="flex flex-col gap-4 p-4">
      <Notice tone="warn" icon={<FlaskConical className="size-4" />}>
        {t("Expérimental, alpha privée : ces actions écrivent sur ton compte MY Epitech, avec ta session. Par défaut tout est à blanc : tu vois la requête, rien ne part.")}
      </Notice>

      <div className="flex flex-col gap-3 text-sm">
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-0.5 accent-(--color-accent)" checked={s.enabled} disabled={toggle.isPending} onChange={(e) => toggle.mutate(e.target.checked)} />
          <span>
            <span className="block text-fg">{t("Expérimental : actions MY")}</span>
            <Hint className="text-xs text-muted">{t("Inscription et désinscription à une séance, une à la fois, toujours après un aperçu et une confirmation. Désactivé par défaut.")}</Hint>
          </span>
        </label>
        {s.enabled && (
          <label className="flex items-start gap-2" title={!s.connected ? t("Connecte-toi d'abord avec Sync") : undefined}>
            <input type="checkbox" className="mt-0.5 accent-(--color-accent)" checked={s.armed} disabled={arm.isPending || (!s.armed && !s.connected)} onChange={(e) => arm.mutate(e.target.checked)} />
            <span>
              <span className="block text-fg">{t("Envoi réel pendant cette session")}</span>
              <Hint className="text-xs text-muted">{t("Sans lui, chaque action est à blanc. Il se désarme quand tu quittes TekBoard ou quand ta session MY Epitech change.")}</Hint>
            </span>
          </label>
        )}
      </div>

      {s.enabled && (
        <section className="flex flex-col">
          <div className="flex items-baseline gap-2 border-b border-ink/6 pb-2">
            <h3 className="mr-auto text-sm font-medium">{t("Séances à venir")}</h3>
            {s.armed ? <Dot tone="warn" ink>{t("Envoi réel armé")}</Dot> : <Dot>{t("À blanc")}</Dot>}
          </div>
          {events.isPending ? (
            <div className="flex justify-center p-6"><Spinner /></div>
          ) : events.error ? (
            <div className="pt-3"><ErrorNote>{asAppError(events.error).message}</ErrorNote></div>
          ) : (events.data?.events.length ?? 0) === 0 ? (
            <EmptyState icon={<CalendarCheck className="size-5" />} title={t("Aucune séance à venir")}>{t("Rien dans la dernière synchronisation. Lance « Sync » pour relire tes séances.")}</EmptyState>
          ) : (
            <ul>{events.data?.events.map((e) => <EventRow key={e.id} event={e} busy={prepare.isPending && prepare.variables?.id === e.id} onAct={(action) => prepare.mutate({ action, id: e.id })} />)}</ul>
          )}
          {events.data && (
            <p className="pt-2 text-xs text-faint">
              {events.data.syncedAt ? t("D'après la synchro {when}. MY Epitech décide : places, délais et prérequis sont vérifiés par le site.", { when: timeAgo(events.data.syncedAt) }) : t("Jamais synchronisé.")}
              {!lite && events.data.notes.length > 0 && <span className="block font-mono">{events.data.notes.join(" · ")}</span>}
            </p>
          )}
        </section>
      )}

      {preview && <ConfirmDialog preview={preview} outcome={outcome} onOutcome={(o) => { setOutcome(o); refresh(); }} onClose={close} />}
    </div>
  );
}

function EventRow({ event: e, busy, onAct }: { event: MyWriteEvent; busy: boolean; onAct: (a: MyWriteAction) => void }) {
  const { action, reason } = actionFor(e);
  const seats = seatsLabel(e);
  return (
    <li className="flex min-h-12 items-center gap-3 border-b border-ink/6 py-2 last:border-b-0">
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          <span className="truncate text-sm text-fg">{e.title}</span>
          {e.exam && <Badge tone="warn">{t("Examen")}</Badge>}
        </span>
        <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-muted">
          <span>{whenLabel(e.start, e.end)}</span>
          {e.module && <Tag>{e.module}</Tag>}
          {seats && <span className={e.full ? "text-warn" : undefined}>{seats}</span>}
        </span>
      </span>
      <Dot tone={e.registered ? "ok" : "neutral"} title={e.checkedAt ? t("Relu sur MY Epitech {when}", { when: timeAgo(e.checkedAt) }) : t("D'après la dernière synchro")}>
        {stateLabel(e.registered)}
      </Dot>
      <Button size="sm" busy={busy} disabled={!action} disabledReason={reason} onClick={() => action && onAct(action)}>
        {action ? `${actionLabel(action)}…` : t("Sur le site")}
      </Button>
    </li>
  );
}

function ConfirmDialog({ preview: p, outcome, onOutcome, onClose }: { preview: MyWritePreview; outcome: MyWriteOutcome | null; onOutcome: (o: MyWriteOutcome) => void; onClose: () => void }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (outcome) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [outcome]);
  const left = secondsLeft(p.expiresAt, now);
  const commit = useMutation({ mutationFn: () => api.myWriteCommit(p.nonce), onSuccess: onOutcome });
  const register = p.action === "register";
  const title = register ? t("S'inscrire à cette séance ?") : t("Te désinscrire de cette séance ?");
  const source = p.stateSource === "site" ? t("relu sur MY Epitech à l'instant") : p.stateSource === "sync" ? t("d'après la dernière synchro") : t("non relu");
  const refused = commit.error ? asAppError(commit.error) : null;

  return (
    <Modal
      open
      onClose={onClose}
      width="w-[680px]"
      title={title}
      description={p.dryRun ? t("À blanc : rien ne sera envoyé, tu verras la requête qui serait partie.") : t("Envoi réel : la requête part sur ton compte MY Epitech.")}
      footer={
        outcome ? (
          <Button variant="primary" onClick={onClose}>{t("Fermer")}</Button>
        ) : (
          <>
            <span className="mr-auto text-xs text-muted">{left > 0 ? plural(left, "Aperçu valable encore {n} seconde", "Aperçu valable encore {n} secondes") : t("Aperçu expiré")}</span>
            <Button variant="ghost" onClick={onClose}>{t("Annuler")}</Button>
            <Button variant="primary" busy={commit.isPending} disabled={left === 0} disabledReason={t("Aperçu expiré : ferme et recommence.")} onClick={() => commit.mutate()}>
              {p.dryRun ? t("Tester à blanc") : register ? t("Confirmer l'inscription") : t("Confirmer la désinscription")}
            </Button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-4 text-sm">
        <dl className="grid grid-cols-[120px_minmax(0,1fr)] gap-x-4 gap-y-1.5">
          <dt className="text-muted">{t("Séance")}</dt>
          <dd className="min-w-0 text-fg">{p.event.title}</dd>
          <dt className="text-muted">{t("Quand")}</dt>
          <dd>{whenLabel(p.event.start, p.event.end)}</dd>
          {p.event.module && (
            <>
              <dt className="text-muted">{t("Module")}</dt>
              <dd><Tag>{p.event.module}</Tag></dd>
            </>
          )}
          {seatsLabel(p.event) && (
            <>
              <dt className="text-muted">{t("Places")}</dt>
              <dd>{seatsLabel(p.event)}{p.event.capacity !== null && <span className="text-muted"> · {t("{n} inscrits sur {c}", { n: p.event.registrations ?? "?", c: p.event.capacity })}</span>}</dd>
            </>
          )}
          <dt className="text-muted">{t("État actuel")}</dt>
          <dd>{stateLabel(p.registered)} <span className="text-muted">({source})</span></dd>
        </dl>

        {p.overlaps.length > 0 && (
          <Notice tone="warn" icon={<TriangleAlert className="size-4" />}>{t("Tu es déjà inscrit à une séance au même moment : {list}.", { list: p.overlaps.join(", ") })}</Notice>
        )}

        <div>
          <p className="mb-1.5 text-xs text-muted">{t("Conséquences")}</p>
          <ul className="flex list-disc flex-col gap-1 pl-4 text-xs leading-relaxed text-fg">
            {p.notes.map((n) => <li key={n}>{noteText(n, p)}</li>)}
          </ul>
        </div>

        <div>
          <p className="mb-1.5 text-xs text-muted">{p.dryRun ? t("Requête qui serait envoyée") : t("Requête envoyée à la confirmation")}</p>
          <CodeView text={requestText(p.request)} className="rounded-md" />
        </div>

        {refused && <ErrorNote title={t("Rien n'a été envoyé")}>{refused.message}</ErrorNote>}
        {outcome && (
          <Notice tone={outcome.dryRun ? "info" : outcome.confirmed ? "ok" : "warn"} icon={outcome.dryRun ? <FlaskConical className="size-4" /> : undefined}>
            <span className="block">{outcomeText(outcome)}</span>
            {outcome.sent && (
              <span className="mt-1 block text-xs text-muted">
                {outcome.error ? t("Réponse HTTP {s}", { s: outcome.error.status || "—" }) + (outcome.error.serverMessage ? ` · ${outcome.error.serverMessage}` : "") + " · " : ""}
                {outcome.registered !== null ? t("État relu : {state}.", { state: stateLabel(outcome.registered) }) : t("État non relu.")}
              </span>
            )}
          </Notice>
        )}
      </div>
    </Modal>
  );
}

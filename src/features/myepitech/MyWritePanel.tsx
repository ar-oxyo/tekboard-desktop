// Private alpha (Rust feature `my-write`): register to, or leave, one MY Epitech session.
// Shown only when the backend has the commands. Off by default, dry run by default, every action
// previewed then confirmed in a dialog, then read back on the site. See docs/alpha/MY-WRITE.md.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarCheck, FlaskConical } from "lucide-react";
import { useState } from "react";
import { Hint, useLite } from "../../components/lite";
import { Badge, Button, Dot, EmptyState, ErrorNote, Notice, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type MyWriteAction, type MyWriteEvent, type MyWriteOutcome, type MyWritePreview } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { t } from "../../lib/i18n";
import { actionFor, actionLabel, seatsLabel, stateLabel, whenLabel } from "../../lib/mywrite";
import { WriteDialog } from "./WriteDialog";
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

      {preview && <WriteDialog preview={preview} outcome={outcome} onOutcome={(o) => { setOutcome(o); refresh(); }} onClose={close} />}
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

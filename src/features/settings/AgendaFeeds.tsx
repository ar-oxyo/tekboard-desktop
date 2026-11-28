// Settings → Accounts → MY Epitech: the agenda subscription link of each account (calfeed).
// Fetched from MY Epitech on a click or pasted; read apart from the sync, on its own schedule.
// The link stays in the backend: only its host and a masked end are shown here.
import { useMutation } from "@tanstack/react-query";
import { CalendarSync, Link2 } from "lucide-react";
import { useState } from "react";
import { Hint } from "../../components/lite";
import { Select } from "../../components/Select";
import { Button, cn, Dot, ErrorNote, Field, Input } from "../../components/ui";
import { api, asAppError, type CalAccount, type CalFeedStatus } from "../../lib/api";
import { linkLabel, linkProblem } from "../../lib/calfeed";
import { timeAgo } from "../../lib/format";
import { useCalStatus } from "../../lib/hooks";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

const ACCOUNT: Record<CalAccount, string> = { student: "Student", aer: "AER" };

export function AgendaFeeds({ minutes, onMinutes }: { minutes: number; onMinutes: (m: number) => void }) {
  const status = useCalStatus();
  const feeds = (status.data?.feeds ?? []).filter((f) => f.available);
  if (!status.data) return status.error ? <ErrorNote>{asAppError(status.error).message}</ErrorNote> : null;
  return (
    <div className="space-y-3 border-t border-line px-4 py-4">
      <div>
        <p className="text-sm">{t("Agenda par abonnement")}</p>
        <Hint>{t("Le lien privé de ton agenda, lu à part de la synchronisation : salles et horaires à jour, séances annulées barrées. Gardé dans un fichier protégé de cet ordinateur, jamais dans les sauvegardes ni montré à Artix.")}</Hint>
      </div>
      {feeds.map((f) => (
        <FeedRow key={f.account} feed={f} several={feeds.length > 1} />
      ))}
      <Field label={t("Actualisation de l'agenda")} hint={t("Indépendante de la synchronisation MY Epitech. Après un échec, TekBoard attend plus longtemps avant de réessayer et garde les dernières séances lues.")}>
        <Select
          label={t("Actualisation de l'agenda")}
          value={String(minutes)}
          onChange={(v) => onMinutes(Number(v))}
          options={[
            { value: "0", label: t("Seulement quand je clique sur « Actualiser »") },
            { value: "15", label: t("Toutes les 15 minutes") },
            { value: "30", label: t("Toutes les 30 minutes") },
            { value: "60", label: t("Toutes les heures") },
            { value: "180", label: t("Toutes les 3 heures") },
          ]}
        />
      </Field>
    </div>
  );
}

function FeedRow({ feed: f, several }: { feed: CalFeedStatus; several: boolean }) {
  const toast = useUi((s) => s.toast);
  const [link, setLink] = useState("");
  const [pasting, setPasting] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const saved = (r: CalFeedStatus) => {
    setLink("");
    setPasting(false);
    if (r.error) toast({ kind: "error", title: t("Lien gardé, mais l'agenda n'a pas pu être lu"), detail: r.error });
    else toast({ kind: "ok", title: t("Agenda ajouté"), detail: r.events === 1 ? t("1 séance à venir.") : t("{n} séances à venir.", { n: r.events }) });
  };
  const fetchLink = useMutation({ mutationFn: () => api.calFetchLink(f.account), onSuccess: saved });
  const setOne = useMutation({ mutationFn: (l: string) => api.calSetLink(f.account, l), onSuccess: saved });
  const remove = useMutation({
    mutationFn: () => api.calRemove(f.account),
    onSuccess: () => {
      setConfirm(false);
      toast({ kind: "ok", title: t("Lien d'agenda retiré"), detail: t("Les séances lues dans l'abonnement ne sont plus affichées.") });
    },
  });
  const problem = link ? linkProblem(link) : null;
  const error = fetchLink.error ?? setOne.error ?? remove.error;
  const busy = fetchLink.isPending || setOne.isPending;
  const fetchButton = (
    <Button
      size="sm"
      icon={<CalendarSync className="size-3.5" />}
      busy={fetchLink.isPending}
      disabled={!f.canFetch || busy}
      disabledReason={f.canFetch ? null : f.account === "aer" ? t("Connecte d'abord le compte AER (Synchroniser ci-dessous).") : t("Connecte-toi d'abord à MY Epitech.")}
      title={t("Demande ton lien d'abonnement à MY Epitech, sur ton propre compte.")}
      onClick={() => fetchLink.mutate()}
    >
      {f.configured ? t("Récupérer à nouveau") : t("Récupérer sur MY Epitech")}
    </Button>
  );

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        {several && <span className="rounded-[3px] bg-ink/8 px-1.5 font-mono text-2xs">{ACCOUNT[f.account]}</span>}
        {f.configured ? (
          <>
            <span className="selectable min-w-0 truncate font-mono text-xs text-muted" title={t("Seuls l'hôte et la fin du lien sont affichés.")}>
              {linkLabel(f)}
            </span>
            <span className="ml-auto">
              {f.error ? (
                <Dot tone="warn" title={f.error}>
                  {f.okAt ? t("Échec, dernière lecture {when}", { when: timeAgo(f.okAt) }) : t("Pas encore lu")}
                </Dot>
              ) : f.okAt ? (
                <Dot tone="ok">{t("Lu {when} · {n} à venir", { when: timeAgo(f.okAt), n: f.events })}</Dot>
              ) : (
                <Dot>{t("Pas encore lu")}</Dot>
              )}
            </span>
          </>
        ) : (
          <>
            <span className="min-w-0 flex-1 text-xs text-faint">{t("Aucun lien d'agenda : récupère-le sur MY Epitech, ou colle-le.")}</span>
            {fetchButton}
          </>
        )}
      </div>
      {f.configured && f.error && <p className="text-xs text-warn">{f.error}</p>}
      {error && <ErrorNote>{asAppError(error).message}</ErrorNote>}

      {(!f.configured || pasting) && (
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!linkProblem(link)) setOne.mutate(link.trim());
          }}
        >
          <Input
            className="min-w-0 flex-1 font-mono text-xs"
            type="url"
            autoComplete="off"
            spellCheck={false}
            placeholder={t("webcal://… ou https://…")}
            aria-label={t("Lien d'abonnement de l'agenda {a}", { a: ACCOUNT[f.account] })}
            value={link}
            onChange={(e) => setLink(e.target.value)}
          />
          <Button size="sm" type="submit" icon={<Link2 className="size-3.5" />} busy={setOne.isPending} disabled={!link || !!problem || busy} disabledReason={!link ? t("Colle d'abord le lien.") : problem}>
            {t("Enregistrer le lien")}
          </Button>
          {pasting && (
            <Button size="sm" variant="ghost" onClick={() => (setPasting(false), setLink(""))}>
              {t("Annuler")}
            </Button>
          )}
        </form>
      )}
      {problem && <p className="text-xs text-warn">{problem}</p>}

      {f.configured && (
        <div className={cn("flex flex-wrap items-center gap-2", confirm && "rounded-md border border-danger/30 bg-danger/10 px-3 py-2")}>
          {confirm ? (
            <>
              <span className="mr-auto text-xs text-danger">{t("Retirer ce lien et les séances lues dans l'abonnement ?")}</span>
              <Button size="sm" variant="danger" busy={remove.isPending} onClick={() => remove.mutate()}>
                {t("Retirer")}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setConfirm(false)}>
                {t("Garder")}
              </Button>
            </>
          ) : (
            <>
              {fetchButton}
              {!pasting && (
                <Button size="sm" variant="ghost" onClick={() => setPasting(true)}>
                  {t("Coller un autre lien")}
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={() => setConfirm(true)}>
                {t("Retirer…")}
              </Button>
            </>
          )}
        </div>
      )}
    </div>
  );
}

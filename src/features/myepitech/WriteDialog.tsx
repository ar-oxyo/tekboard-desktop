// Private alpha (Rust feature `my-write`): the confirmation dialogs of every write to MY Epitech,
// by hand or as a pre-registration. They say, before anything leaves: the action, the session,
// the slot, where it goes, what is sent, from which account, and what follows. The request
// itself sits in "Détails techniques", the session token shown as bullets. See docs/alpha/MY-WRITE.md.
import { useMutation } from "@tanstack/react-query";
import { ChevronRight, FlaskConical, TriangleAlert } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Modal } from "../../components/Modal";
import { Button, ErrorNote, Notice, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type MyActivity, type MyPrereg, type MyPreregPreview, type MyWriteOutcome, type MyWritePreview, type MyWriteRequest } from "../../lib/api";
import { hours, kindLabel, preregNoteText, requestLines, sentDataText } from "../../lib/activities";
import { plural, t } from "../../lib/i18n";
import { noteText, outcomeText, secondsLeft, stateLabel, whenLabel } from "../../lib/mywrite";

/** One line of the facts list. */
function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="min-w-0 text-fg">{children}</dd>
    </>
  );
}

function Facts({ children }: { children: ReactNode }) {
  return <dl className="grid grid-cols-[132px_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">{children}</dl>;
}

function Bullets({ items }: { items: string[] }) {
  return (
    <ul className="flex list-disc flex-col gap-1 pl-4 text-sm leading-relaxed text-fg marker:text-faint">
      {items.map((x) => (
        <li key={x}>{x}</li>
      ))}
    </ul>
  );
}

/** Method, endpoint, the headers (the session as bullets), the payload; after the send, the answer. */
export function TechnicalDetails({ request, outcome }: { request: MyWriteRequest; outcome?: MyWriteOutcome | null }) {
  return (
    <details className="group rounded-(--btn-radius) border border-line">
      <summary className="flex h-9 cursor-pointer list-none items-center gap-2 px-3 text-sm text-muted transition-colors duration-150 select-none hover:text-fg [&::-webkit-details-marker]:hidden">
        <ChevronRight aria-hidden className="size-3.5 text-faint transition-transform duration-150 group-open:rotate-90" />
        {t("Détails techniques")}
      </summary>
      <div className="selectable flex flex-col gap-3 border-t border-line px-3 py-3 font-mono text-xs">
        <dl className="grid grid-cols-[96px_minmax(0,1fr)] gap-x-3 gap-y-1">
          <dt className="text-faint">{t("Méthode")}</dt>
          <dd className="text-fg">{request.method}</dd>
          <dt className="text-faint">{t("Adresse")}</dt>
          <dd className="break-all text-fg">{request.url}</dd>
        </dl>
        <div>
          <p className="mb-1 text-faint">{t("En-têtes")}</p>
          {requestLines(request).map(([k, v]) => (
            <p key={k} className="break-all text-fg">
              <span className="text-muted">{k}:</span> {v}
            </p>
          ))}
        </div>
        <div>
          <p className="mb-1 text-faint">{t("Contenu envoyé")}</p>
          <p className="text-fg">{request.body ?? t("(aucun)")}</p>
        </div>
        {outcome && (
          <div className="border-t border-line pt-3">
            <p className="mb-1 text-faint">{t("Réponse")}</p>
            {outcome.dryRun ? (
              <p className="text-fg">{t("Rien envoyé (à blanc).")}</p>
            ) : (
              <>
                <p className="text-fg">{outcome.httpStatus !== null ? t("HTTP {s}", { s: outcome.httpStatus }) : t("Pas de réponse")}</p>
                {outcome.error?.serverMessage && <p className="break-words text-muted">{outcome.error.serverMessage}</p>}
                <p className="text-muted">
                  {outcome.registered !== null
                    ? t("État relu : {state}", {
                        state: stateLabel(outcome.registered),
                      })
                    : t("État non relu")}
                </p>
              </>
            )}
          </div>
        )}
      </div>
    </details>
  );
}

function useCountdown(expiresAt: number, stopped: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (stopped) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [stopped]);
  // Never more than the nonce's 60 s (the clocks round differently).
  return Math.min(60, secondsLeft(expiresAt, now));
}

function Countdown({ left }: { left: number }) {
  return <span className="mr-auto text-xs text-muted tabular-nums">{left > 0 ? plural(left, "Aperçu valable encore {n} seconde", "Aperçu valable encore {n} secondes") : t("Aperçu expiré")}</span>;
}

/** Registering to, or leaving, a session or one of its slots. */
export function WriteDialog({ preview: p, outcome, onOutcome, onClose }: { preview: MyWritePreview; outcome: MyWriteOutcome | null; onOutcome: (o: MyWriteOutcome) => void; onClose: () => void }) {
  const left = useCountdown(p.expiresAt, !!outcome);
  const commit = useMutation({
    mutationFn: () => api.myWriteCommit(p.nonce),
    onSuccess: onOutcome,
  });
  const register = p.action === "register";
  const slot = p.slot;
  const title = register ? (slot ? t("Prendre ce créneau ?") : t("S'inscrire à cette séance ?")) : slot ? t("Libérer ce créneau ?") : t("Te désinscrire de cette séance ?");
  const source = p.stateSource === "site" ? t("relu sur MY Epitech à l'instant") : p.stateSource === "sync" ? t("d'après la dernière synchro") : t("non relu");
  const refused = commit.error ? asAppError(commit.error) : null;
  const action = register ? (slot ? t("Inscription à un créneau") : t("Inscription à la séance")) : slot ? t("Désinscription du créneau") : t("Désinscription de la séance");

  return (
    <Modal
      open
      onClose={onClose}
      width="w-[680px]"
      title={title}
      description={p.dryRun ? t("À blanc : rien ne sera envoyé, tu verras la requête qui serait partie.") : t("Envoi réel : la requête part sur ton compte MY Epitech.")}
      footer={
        outcome ? (
          <Button variant="primary" onClick={onClose}>
            {t("Fermer")}
          </Button>
        ) : (
          <>
            <Countdown left={left} />
            <Button variant="ghost" onClick={onClose}>
              {t("Annuler")}
            </Button>
            <Button variant="primary" busy={commit.isPending} disabled={left === 0} disabledReason={t("Aperçu expiré : ferme et recommence.")} onClick={() => commit.mutate()}>
              {p.dryRun ? t("Tester à blanc") : register ? t("Confirmer l'inscription") : t("Confirmer la désinscription")}
            </Button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-5">
        <Facts>
          <Fact label={t("Action")}>{action}</Fact>
          <Fact label={t("Activité")}>
            <span className="flex flex-wrap items-baseline gap-x-2">
              {p.event.title}
              {p.event.module && <Tag>{p.event.module}</Tag>}
            </span>
          </Fact>
          <Fact label={slot ? t("Créneau") : t("Quand")}>{slot ? `${whenLabel(slot.start, null).split(",")[0]}, ${hours(slot.start, slot.end)}` : whenLabel(p.event.start, p.event.end)}</Fact>
          {p.event.capacity !== null && (
            <Fact label={t("Places")}>
              {t("{n} inscrits sur {c}", {
                n: p.event.registrations ?? "?",
                c: p.event.capacity,
              })}
            </Fact>
          )}
          <Fact label={t("État actuel")}>
            {stateLabel(p.registered)} <span className="text-muted">({source})</span>
          </Fact>
          <Fact label={t("Destination")}>{t("MY Epitech ({host})", { host: p.destination })}</Fact>
          <Fact label={t("Compte")}>{p.account ?? t("Ta session MY Epitech")}</Fact>
          <Fact label={t("Données transmises")}>
            <Bullets items={p.sentData.map(sentDataText)} />
          </Fact>
        </Facts>

        {p.overlaps.length > 0 && (
          <Notice tone="warn" icon={<TriangleAlert className="size-4" />}>
            {t("Tu es déjà inscrit à une séance au même moment : {list}.", {
              list: p.overlaps.join(", "),
            })}
          </Notice>
        )}

        <div>
          <p className="mb-2 text-sm font-medium text-fg">{t("Conséquences")}</p>
          <Bullets items={p.notes.map((n) => noteText(n, p))} />
        </div>

        <TechnicalDetails request={p.request} outcome={outcome} />

        {refused && <ErrorNote title={t("Rien n'a été envoyé")}>{refused.message}</ErrorNote>}
        {outcome && (
          <Notice tone={outcome.dryRun ? "info" : outcome.confirmed ? "ok" : "warn"} icon={outcome.dryRun ? <FlaskConical className="size-4" /> : undefined}>
            <span className="block">{outcomeText(outcome)}</span>
            {outcome.sent && (
              <span className="mt-1 block text-xs text-muted">
                {outcome.httpStatus !== null ? t("Réponse HTTP {s}", { s: outcome.httpStatus }) : t("Pas de réponse HTTP")}
                {" · "}
                {outcome.registered !== null
                  ? t("État relu : {state}.", {
                      state: stateLabel(outcome.registered),
                    })
                  : t("État non relu.")}
              </span>
            )}
          </Notice>
        )}
      </div>
    </Modal>
  );
}

/** A pre-registration: the preview is asked again when the automatic consent is ticked or not. */
export function PreregDialog({ activity, slotIds, onClose, onDone }: { activity: MyActivity; slotIds: number[]; onClose: () => void; onDone: (p: MyPrereg) => void }) {
  const [auto, setAuto] = useState(false);
  const [preview, setPreview] = useState<MyPreregPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setPreview(null);
    setError(null);
    api
      .myPreregPrepare(activity.id, slotIds, auto)
      .then((p) => live && setPreview(p))
      .catch((e) => live && setError(asAppError(e).message));
    return () => {
      live = false;
    };
  }, [activity.id, slotIds, auto]);
  const left = useCountdown(preview?.expiresAt ?? 0, !preview);
  const commit = useMutation({
    mutationFn: (nonce: string) => api.myPreregCommit(nonce),
    onSuccess: onDone,
  });
  const p = preview;

  return (
    <Modal
      open
      onClose={onClose}
      width="w-[680px]"
      title={t("Préinscrire à cette séance ?")}
      description={t("TekBoard surveille la séance et agit quand une place se libère, tant qu'il est ouvert.")}
      footer={
        <>
          {p && <Countdown left={left} />}
          <Button variant="ghost" onClick={onClose}>
            {t("Annuler")}
          </Button>
          <Button variant="primary" busy={commit.isPending} disabled={!p || left === 0} disabledReason={!p ? t("Aperçu en préparation") : t("Aperçu expiré : ferme et recommence.")} onClick={() => p && commit.mutate(p.nonce)}>
            {auto ? t("Autoriser et préinscrire") : t("Préinscrire")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-5">
        <label className="flex items-start gap-2.5 rounded-(--btn-radius) border border-line px-3 py-2.5 text-sm">
          <input type="checkbox" className="mt-0.5 accent-(--color-accent)" checked={auto} onChange={(e) => setAuto(e.target.checked)} />
          <span>
            <span className="block text-fg">{t("J'autorise TekBoard à m'inscrire tout seul à cette séance")}</span>
            <span className="block text-xs text-muted">{t("Une seule inscription, puis une notification. Sans cette case, TekBoard te prévient et tu confirmes. Révocable à tout moment.")}</span>
          </span>
        </label>

        {error && <ErrorNote title={t("Préinscription impossible")}>{error}</ErrorNote>}
        {!p && !error && (
          <p className="flex items-center gap-2 text-sm text-muted">
            <Spinner /> {t("Préparation de l'aperçu…")}
          </p>
        )}
        {p && (
          <>
            <Facts>
              <Fact label={t("Action")}>{p.auto ? t("Préinscription automatique") : t("Préinscription, sur confirmation")}</Fact>
              <Fact label={t("Activité")}>
                <span className="flex flex-wrap items-baseline gap-x-2">
                  {p.activity.title}
                  {p.activity.module && <Tag>{p.activity.module}</Tag>}
                  <span className="text-xs text-muted">{kindLabel(p.activity.kind)}</span>
                </span>
              </Fact>
              <Fact label={t("Quand")}>{whenLabel(p.activity.start, p.activity.end)}</Fact>
              {p.slots.length > 0 && (
                <Fact label={t("Créneaux voulus")}>
                  <ol className="flex flex-col gap-0.5 tabular-nums">
                    {p.slots.map((s, i) => (
                      <li key={s.id}>
                        <span className="text-muted">{i + 1}.</span> {hours(s.start, s.end)}
                      </li>
                    ))}
                  </ol>
                </Fact>
              )}
              <Fact label={t("Destination")}>{t("MY Epitech ({host})", { host: p.destination })}</Fact>
              <Fact label={t("Compte")}>{p.account ?? t("Ta session MY Epitech")}</Fact>
              <Fact label={t("Données transmises")}>
                <Bullets items={p.sentData.map(sentDataText)} />
              </Fact>
            </Facts>
            {p.auto && !p.armed && <Notice tone="warn">{t("L'envoi réel n'est pas armé pour cette session : tant qu'il ne l'est pas, TekBoard te prévient seulement.")}</Notice>}
            <div>
              <p className="mb-2 text-sm font-medium text-fg">{t("Conséquences")}</p>
              <Bullets items={p.notes.map(preregNoteText)} />
            </div>
            <TechnicalDetails request={p.request} />
            {commit.error && <ErrorNote title={t("Rien n'a été enregistré")}>{asAppError(commit.error).message}</ErrorNote>}
          </>
        )}
      </div>
    </Modal>
  );
}

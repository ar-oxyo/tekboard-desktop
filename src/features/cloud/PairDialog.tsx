// Pairing a phone (or a second computer) with this desktop: a QR code (the link's secret
// part never reaches the server), then the same 6-digit code on both screens, then a
// confirmation here. Joining from a second computer is the mirror image: paste the link,
// compare the code, confirm on the first computer.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Laptop, Smartphone } from "lucide-react";
import { useEffect, useState } from "react";
import { CopyButton } from "../../components/CopyButton";
import { Modal } from "../../components/Modal";
import { Button, cn, ErrorNote, Field, Input, Spinner } from "../../components/ui";
import { api, asAppError, type CloudPairStart } from "../../lib/api";
import { expiresIn, groupCode, looksLikePairLink } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

/** Always dark modules on a light ground, in both modes: phone cameras read inverted codes badly. */
export function Qr({ qr, className = "size-52" }: { qr: CloudPairStart["qr"]; className?: string }) {
  return (
    <svg viewBox={`0 0 ${qr.size} ${qr.size}`} role="img" aria-label={t("QR code d'association")} className={cn("rounded-md bg-fg text-bg in-data-[mode=light]:bg-surface in-data-[mode=light]:text-fg", className)} shapeRendering="crispEdges">
      <path d={qr.path} fill="currentColor" />
    </svg>
  );
}

/** The 6-digit code, in the display voice: the one figure that matters on this screen. */
export function PairCode({ code }: { code: string }) {
  return <p className="display text-3xl tracking-wide text-fg tabular-nums">{groupCode(code)}</p>;
}

/** The pairing itself (start, wait for the phone's code, confirm, cancel), shared by the dialog
 *  and the Phone screen. `round` starts a fresh code when it changes (a new QR after expiry). */
export function usePairing(kind: "mobile" | "desktop", onDone: () => void, round = 0) {
  const toast = useUi((s) => s.toast);
  const qc = useQueryClient();
  const [name, setName] = useState(kind === "mobile" ? t("Mon téléphone") : t("Mon autre ordinateur"));
  const [done, setDone] = useState(false);
  const start = useQuery({ queryKey: ["cloud", "pair", kind, round], queryFn: () => api.cloudPairStart(kind), retry: false, staleTime: Infinity, gcTime: 0 });
  const pairId = start.data?.pairId;
  const poll = useQuery({
    queryKey: ["cloud", "pair-poll", pairId],
    queryFn: () => api.cloudPairPoll(pairId ?? ""),
    enabled: !!pairId && !done,
    retry: false,
    refetchInterval: (q) => (q.state.data?.code || q.state.error ? false : 2000),
  });
  const confirm = useMutation({
    mutationFn: () => api.cloudPairConfirm(pairId ?? "", name.trim()),
    onSuccess: (d) => {
      setDone(true);
      toast({ kind: "ok", title: kind === "mobile" ? t("Téléphone associé") : t("Ordinateur lié"), detail: t("« {name} » reçoit maintenant les copies que tu as activées.", { name: d.name }) });
      void qc.invalidateQueries({ queryKey: ["cloud"] });
      onDone();
    },
  });
  /** Gives up the current pairing on the server (no-op once confirmed). */
  const cancel = () => {
    if (pairId && !done) void api.cloudPairCancel(pairId).catch(() => undefined);
  };
  return { start, poll, confirm, name, setName, cancel, code: poll.data?.code ?? null, error: start.error ?? poll.error ?? confirm.error };
}

export function PairDialog({ kind, onClose }: { kind: "mobile" | "desktop"; onClose: () => void }) {
  const { start, confirm, name, setName, cancel, code, error } = usePairing(kind, onClose);
  const close = () => {
    cancel();
    onClose();
  };
  const Icon = kind === "mobile" ? Smartphone : Laptop;

  return (
    <Modal
      open
      onClose={close}
      title={kind === "mobile" ? t("Associer un téléphone") : t("Lier un autre ordinateur")}
      description={kind === "mobile" ? t("Le téléphone lira tes copies, sans rien pouvoir modifier.") : t("L'autre ordinateur aura le même compte, avec sa propre clé.")}
      width="w-[560px]"
    >
      {error ? (
        <div className="space-y-3">
          <ErrorNote>{asAppError(error).message}</ErrorNote>
          <div className="flex justify-end">
            <Button variant="ghost" onClick={close}>
              {t("Fermer")}
            </Button>
          </div>
        </div>
      ) : !start.data ? (
        <div className="flex items-center gap-2 py-8 text-sm text-muted">
          <Spinner /> {t("Préparation du code…")}
        </div>
      ) : !code ? (
        <div className="flex flex-col gap-5 sm:flex-row">
          {kind === "mobile" ? (
            <Qr qr={start.data.qr} />
          ) : (
            <div className="flex size-52 shrink-0 items-center justify-center rounded-md bg-well">
              <Icon className="size-10 text-faint" />
            </div>
          )}
          <ol className="flex min-w-0 flex-1 list-decimal flex-col gap-2 pl-4 text-sm text-muted marker:text-faint">
            {kind === "mobile" ? (
              <>
                <li>{t("Ouvre l'appareil photo du téléphone et vise ce code.")}</li>
                <li>{t("Ajoute la page TekBoard à l'écran d'accueil si tu veux la retrouver.")}</li>
                <li>{t("Un code à 6 chiffres va s'afficher ici et sur le téléphone.")}</li>
              </>
            ) : (
              <>
                <li>{t("Sur l'autre ordinateur : Réglages › Confidentialité › « Lier à un compte existant ».")}</li>
                <li>{t("Colle ce lien là-bas.")}</li>
                <li>{t("Un code à 6 chiffres va s'afficher sur les deux écrans.")}</li>
              </>
            )}
            <li className="flex items-center gap-2 pt-2 text-xs text-faint marker:content-none">
              <Spinner /> {t("En attente, le code expire {when}", { when: expiresIn(start.data.expiresAt) })}
            </li>
            {kind === "desktop" && (
              <li className="marker:content-none">
                <CopyButton text={start.data.link} label={t("Copier le lien d'association")} />
              </li>
            )}
          </ol>
        </div>
      ) : (
        <div className="space-y-4">
          <div className="flex flex-col items-start gap-1">
            <span className="text-xs text-faint">{t("Code affiché sur l'autre appareil ?")}</span>
            <PairCode code={code} />
            <p className="max-w-[56ch] text-sm text-muted">{t("Confirme seulement si c'est exactement le même. Sinon, quelqu'un d'autre a lu ton code : annule.")}</p>
          </div>
          <Field label={t("Nom de l'appareil")}>
            <Input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
          </Field>
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={close}>
              {t("Ce n'est pas le même code")}
            </Button>
            <Button variant="primary" icon={<Check className="size-3.5" />} busy={confirm.isPending} disabled={!name.trim()} disabledReason={t("Donne un nom à l'appareil.")} onClick={() => confirm.mutate()}>
              {t("C'est le même, associer")}
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}

/** On a second computer: paste the link shown by the first one. */
export function JoinDialog({ onClose }: { onClose: () => void }) {
  const toast = useUi((s) => s.toast);
  const [link, setLink] = useState("");
  const start = useMutation({ mutationFn: () => api.cloudJoinStart(link.trim()) });
  const poll = useQuery({
    queryKey: ["cloud", "join-poll"],
    queryFn: () => api.cloudJoinPoll(),
    enabled: !!start.data,
    retry: false,
    refetchInterval: (q) => (q.state.data || q.state.error ? false : 2000),
  });
  useEffect(() => {
    if (poll.data) {
      toast({ kind: "ok", title: t("Ordinateur lié à ton compte"), detail: t("Les copies restent désactivées ici tant que tu ne les actives pas.") });
      onClose();
    }
  }, [poll.data, onClose, toast]);
  const problem = link && !looksLikePairLink(link) ? t("Ce n'est pas un lien d'association (il finit par /m/pair#…).") : null;
  const error = start.error ?? poll.error;
  return (
    <Modal open onClose={onClose} title={t("Lier à un compte existant")} description={t("Sur ton premier ordinateur : Réglages › Confidentialité › « Lier un autre ordinateur », puis copie le lien.")} width="w-[520px]">
      {!start.data ? (
        <form
          className="space-y-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (link && !problem) start.mutate();
          }}
        >
          <Field label={t("Lien d'association")}>
            <Input className="font-mono text-xs" autoComplete="off" value={link} onChange={(e) => setLink(e.target.value)} placeholder="https://…/m/pair#…" />
          </Field>
          {problem && <p className="text-xs text-warn">{problem}</p>}
          {error && <ErrorNote>{asAppError(error).message}</ErrorNote>}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose}>
              {t("Annuler")}
            </Button>
            <Button variant="primary" type="submit" busy={start.isPending} disabled={!link || !!problem} disabledReason={!link ? t("Colle d'abord le lien.") : problem}>
              {t("Continuer")}
            </Button>
          </div>
        </form>
      ) : (
        <div className="space-y-3">
          <span className="text-xs text-faint">{t("Le même code doit s'afficher sur ton premier ordinateur")}</span>
          <PairCode code={start.data.code} />
          <p className="text-sm text-muted">{t("Confirme là-bas. Cet écran se ferme seul ensuite.")}</p>
          {error ? (
            <ErrorNote>{asAppError(error).message}</ErrorNote>
          ) : (
            <p className="flex items-center gap-2 text-xs text-faint">
              <Spinner /> {t("En attente de la confirmation…")}
            </p>
          )}
        </div>
      )}
    </Modal>
  );
}

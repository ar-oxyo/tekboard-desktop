// Associating a phone, in order: what to share, the QR code, the phone opens the link, the
// 6-digit code to confirm here. The logic is PairDialog's (`usePairing`); this is its screen.
import { Check, Copy, Scan, Smartphone } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Card, cn, ErrorNote, Field, Input, Meter, Notice, Spinner } from "../../components/ui";
import { type CloudStatus } from "../../lib/api";
import { CATEGORY_ORDER } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { clock, PAIR_LABEL, pairStepNow, secondsLeft, stepStates, type PairStep } from "../../lib/phone";
import { asAppError } from "../../lib/api";
import { CategoryList } from "../cloud/MobileParts";
import { PairCode, Qr, usePairing } from "../cloud/PairDialog";
import type { LinkState } from "./PhoneArt";

function Stepper({ now }: { now: PairStep }) {
  return (
    <ol className="flex flex-wrap items-center gap-x-1 gap-y-1 border-b border-line px-5 py-3 text-sm">
      {stepStates(now).map(({ step, state }, i) => (
        <li key={step} className="flex items-center gap-1" aria-current={state === "now" ? "step" : undefined}>
          {i > 0 && <span aria-hidden className="mx-1 h-px w-5 bg-line-strong" />}
          <span className={cn("flex size-5 items-center justify-center rounded-full text-2xs tabular-nums", state === "done" ? "bg-accent text-bg" : state === "now" ? "border border-accent text-accent" : "border border-line-strong text-faint")}>
            {state === "done" ? <Check className="size-3" /> : i + 1}
          </span>
          <span className={cn(state === "now" ? "font-medium text-fg" : state === "done" ? "text-muted" : "text-faint")}>{PAIR_LABEL[step]()}</span>
        </li>
      ))}
    </ol>
  );
}

export function PairFlow({ status, onClose, onLink }: { status: CloudStatus; onClose: () => void; onLink: (s: LinkState) => void }) {
  const [stage, setStage] = useState<"categories" | "pairing">("categories");
  const [code, setCode] = useState<string | null>(null);
  const canGo = status.categories.some((c) => c.enabled && c.id !== "presence");
  useEffect(() => {
    onLink(stage === "pairing" ? "linking" : "idle");
    return () => onLink("idle");
  }, [stage, onLink]);
  return (
    <Card>
      <Stepper now={pairStepNow({ stage, code })} />
      {stage === "categories" ? (
        <div className="flex flex-col gap-3 px-5 py-4">
          <div>
            <h2 className="display text-lg font-bold">{t("Ce que le téléphone peut lire")}</h2>
            <p className="text-sm text-muted">{t("Chaque catégorie est chiffrée ici avant de partir. Tu pourras changer d'avis à tout moment.")}</p>
          </div>
          <CategoryList status={status} ids={CATEGORY_ORDER} />
          <div className="flex flex-wrap justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={onClose}>
              {t("Annuler")}
            </Button>
            <Button variant="primary" disabled={!canGo} disabledReason={t("Active au moins Agenda, Projets, Organisation ou Stats.")} onClick={() => setStage("pairing")}>
              {t("Afficher le QR code")}
            </Button>
          </div>
        </div>
      ) : (
        <Pairing onClose={onClose} onCode={setCode} onLink={onLink} />
      )}
    </Card>
  );
}

function Pairing({ onClose, onCode, onLink }: { onClose: () => void; onCode: (c: string | null) => void; onLink: (s: LinkState) => void }) {
  const [round, setRound] = useState(0);
  const [done, setDone] = useState(false);
  const { start, confirm, name, setName, cancel, code, error } = usePairing(
    "mobile",
    () => {
      setDone(true);
      onLink("linked");
    },
    round,
  );
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => window.clearInterval(id);
  }, []);
  useEffect(() => onCode(code), [code, onCode]);
  const [total, setTotal] = useState(300);
  const expiresAt = start.data?.expiresAt;
  useEffect(() => {
    if (expiresAt) setTotal(Math.max(1, secondsLeft(expiresAt)));
  }, [expiresAt]);
  const left = expiresAt ? secondsLeft(expiresAt, now) : total;
  const expired = !!expiresAt && left === 0 && !code;
  const close = () => {
    cancel();
    onClose();
  };
  const fresh = () => {
    cancel();
    setRound(round + 1);
  };

  if (done)
    return (
      <div className="flex flex-col items-start gap-3 px-5 py-6">
        <p className="flex items-center gap-2 text-md font-medium text-fg">
          <Check className="size-5 text-ok" />
          {t("« {name} » est associé", { name: name.trim() })}
        </p>
        <p className="max-w-[60ch] text-sm text-muted">{t("Il lit maintenant les catégories que tu as activées, sans rien pouvoir modifier.")}</p>
        <Button variant="primary" onClick={onClose}>
          {t("Terminer")}
        </Button>
      </div>
    );
  if (error)
    return (
      <div className="flex flex-col gap-3 px-5 py-4">
        <ErrorNote>{asAppError(error).message}</ErrorNote>
        <div className="flex justify-end">
          <Button variant="ghost" onClick={close}>
            {t("Fermer")}
          </Button>
        </div>
      </div>
    );
  if (!start.data)
    return (
      <div className="flex items-center gap-2 px-5 py-10 text-sm text-muted">
        <Spinner /> {t("Préparation du code…")}
      </div>
    );

  if (code)
    return (
      <div className="flex flex-col gap-4 px-5 py-4">
        <div className="flex flex-col items-start gap-1">
          <span className="text-xs text-faint">{t("Code affiché sur le téléphone ?")}</span>
          <PairCode code={code} />
          <p className="max-w-[56ch] text-sm text-muted">{t("Confirme seulement si c'est exactement le même. Sinon, quelqu'un d'autre a lu ton code : annule.")}</p>
        </div>
        <div className="max-w-sm">
          <Field label={t("Nom de l'appareil")}>
            <Input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
          </Field>
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" onClick={close}>
            {t("Ce n'est pas le même code")}
          </Button>
          <Button variant="primary" icon={<Check className="size-3.5" />} busy={confirm.isPending} disabled={!name.trim()} disabledReason={t("Donne un nom à l'appareil.")} onClick={() => confirm.mutate()}>
            {t("C'est le même, associer")}
          </Button>
        </div>
      </div>
    );

  return (
    <div className="flex flex-col gap-5 px-5 py-5 @2xl:flex-row @2xl:items-center">
      <div className="flex shrink-0 flex-col items-center gap-3">
        <div className={cn("rounded-xl bg-fg p-3 shadow-(--shadow-pop) in-data-[mode=light]:bg-surface", expired && "opacity-30")}>
          <Qr qr={start.data.qr} className="size-56" />
        </div>
        <div className="flex w-56 flex-col gap-1.5">
          <Meter value={left} max={total} tone={left < 60 ? "warn" : "accent"} label={t("Temps restant")} />
          <p className="text-center text-xs text-faint tabular-nums">{expired ? t("expiré") : t("Expire dans {when}", { when: clock(left) })}</p>
          <Button
            size="sm"
            variant="ghost"
            icon={<Copy className="size-3.5" />}
            disabled={expired}
            disabledReason={t("Ce code a expiré. Il ne servait qu'une fois.")}
            onClick={() =>
              void navigator.clipboard.writeText(start.data!.link).then(
                () => useUi.getState().toast({ kind: "ok", title: t("Lien copié") }),
                () => useUi.getState().toast({ kind: "error", title: t("Copie impossible : sélectionne le texte et copie-le à la main.") }),
              )
            }
          >
            {t("Copier le lien")}
          </Button>
        </div>
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-4">
        <ol className="flex flex-col gap-3 text-sm">
          <li className="flex items-start gap-3">
            <Scan className="mt-0.5 size-4 shrink-0 text-accent" />
            <span className="text-fg">{t("Vise ce code avec l'appareil photo du téléphone.")}</span>
          </li>
          <li className="flex items-start gap-3">
            <Smartphone className="mt-0.5 size-4 shrink-0 text-accent" />
            <span className="text-fg">{t("Ouvre le lien : un code à 6 chiffres s'affiche ici et là-bas.")}</span>
          </li>
        </ol>
        {expired ? (
          <Notice tone="warn" action={<Button size="sm" variant="primary" onClick={fresh}>{t("Nouveau QR code")}</Button>}>
            {t("Ce code a expiré. Il ne servait qu'une fois.")}
          </Notice>
        ) : (
          <p className="flex items-center gap-2 text-xs text-faint">
            <Spinner /> {t("En attente du téléphone…")}
          </p>
        )}
        <div>
          <Button variant="ghost" onClick={close}>
            {t("Annuler")}
          </Button>
        </div>
      </div>
    </div>
  );
}

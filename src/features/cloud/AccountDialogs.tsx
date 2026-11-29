// The recovery kit (shown once, after the account is created) and the recovery itself.
import { useMutation } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { useState } from "react";
import { CopyButton } from "../../components/CopyButton";
import { Modal } from "../../components/Modal";
import { Button, ErrorNote, Field, Input } from "../../components/ui";
import { api, asAppError } from "../../lib/api";
import { recoveryRows, serverProblem } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

/** Shown once: TekBoard never writes the kit to disk, so closing needs an explicit "kept it". */
export function RecoveryKitDialog({ code, onClose }: { code: string; onClose: () => void }) {
  const [kept, setKept] = useState(false);
  return (
    <Modal open onClose={() => kept && onClose()} title={t("Ton kit de récupération")} description={t("Il remplace la clé de cet ordinateur si tu le perds. Montré une seule fois : TekBoard ne le garde pas.")} width="w-[560px]">
      <div className="space-y-4">
        <div className="rounded-(--btn-radius) bg-well px-4 py-3">
          {recoveryRows(code).map((row) => (
            <p key={row} className="selectable font-mono text-sm tracking-wide text-fg">
              {row}
            </p>
          ))}
        </div>
        <ul className="list-disc space-y-1 pl-4 text-sm text-muted marker:text-faint">
          <li>{t("Imprime-le ou range-le dans ton gestionnaire de mots de passe, pas sur cet ordinateur.")}</li>
          <li>{t("Il sert seulement à enregistrer une nouvelle clé d'ordinateur et à révoquer l'ancienne : il ne lit aucune donnée.")}</li>
          <li>{t("Sans lui, perdre cet ordinateur oblige à créer un nouveau compte.")}</li>
        </ul>
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" className="size-4 accent-accent" checked={kept} onChange={(e) => setKept(e.target.checked)} />
          {t("J'ai rangé mon kit en lieu sûr")}
        </label>
        <div className="flex justify-end gap-2">
          <CopyButton text={code} label={t("Copier le kit")} />
          <Button variant="primary" disabled={!kept} disabledReason={t("Coche d'abord la case : le kit ne sera plus montré.")} onClick={onClose}>
            {t("Terminé")}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

export function RecoverDialog({ server: initial, onClose }: { server: string; onClose: () => void }) {
  const toast = useUi((s) => s.toast);
  const [server, setServer] = useState(initial);
  const [code, setCode] = useState("");
  const recover = useMutation({
    mutationFn: () => api.cloudRecover(server.trim(), code),
    onSuccess: () => {
      toast({ kind: "ok", title: t("Compte récupéré"), detail: t("Les anciens appareils sont révoqués. Associe de nouveau ton téléphone.") });
      onClose();
    },
  });
  const problem = serverProblem(server);
  return (
    <Modal open onClose={onClose} title={t("Récupérer mon compte")} description={t("Avec le kit reçu à la création du compte. Une nouvelle clé remplace l'ancienne, et tous les anciens appareils sont révoqués.")} width="w-[520px]">
      <form
        className="space-y-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (!problem && code.trim()) recover.mutate();
        }}
      >
        <Field label={t("Serveur TekConnect")}>
          <Input className="font-mono text-xs" value={server} onChange={(e) => setServer(e.target.value)} placeholder="https://…" />
        </Field>
        <Field label={t("Kit de récupération")} hint={t("Majuscules, espaces et tirets ne comptent pas. Une faute de frappe est détectée.")}>
          <textarea
            className="selectable block min-h-20 w-full rounded-(--btn-radius) border border-line bg-surface px-3 py-2 font-mono text-xs text-fg focus:border-accent focus:outline-none"
            spellCheck={false}
            autoComplete="off"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder="TKR1-…"
          />
        </Field>
        {recover.error && <ErrorNote>{asAppError(recover.error).message}</ErrorNote>}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            {t("Annuler")}
          </Button>
          <Button variant="primary" type="submit" icon={<KeyRound className="size-3.5" />} busy={recover.isPending} disabled={!!problem || !code.trim()} disabledReason={problem ?? t("Colle d'abord ton kit.")}>
            {t("Récupérer")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

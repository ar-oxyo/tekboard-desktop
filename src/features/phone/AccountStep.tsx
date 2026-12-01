// A server is chosen but there is no account yet: a display name, then "Créer mon compte".
// The recovery kit is shown by the page (it outlives this step).
import { useMutation } from "@tanstack/react-query";
import { ArrowLeft, UserPlus } from "lucide-react";
import { useState } from "react";
import { Button, ErrorNote, Field, Input } from "../../components/ui";
import { api, asAppError } from "../../lib/api";
import { serverProblem } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { hostingOf } from "../../lib/phone";
import { RecoverDialog } from "../cloud/AccountDialogs";
import { JoinDialog } from "../cloud/PairDialog";

export function AccountStep({ server, onBack, onCreated }: { server: string; onBack: () => void; onCreated: (kit: string) => void }) {
  const [name, setName] = useState("");
  const [dialog, setDialog] = useState<"recover" | "join" | null>(null);
  const problem = serverProblem(server);
  const create = useMutation({ mutationFn: () => api.cloudCreate(server, name.trim()), onSuccess: (r) => onCreated(r.recoveryCode) });
  const host = server.replace(/^https?:\/\//, "");
  return (
    <div className="flex max-w-xl flex-col gap-4">
      <div>
        <Button variant="ghost" size="sm" icon={<ArrowLeft className="size-3.5" />} onClick={onBack}>
          {t("Changer de serveur")}
        </Button>
      </div>
      <p className="text-sm text-muted">
        {hostingOf(server) === "official" ? t("Serveur officiel TekBoard") : t("Ton serveur")} <span className="selectable font-mono text-xs text-fg">{host}</span>
      </p>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (!problem && name.trim()) create.mutate();
        }}
      >
        <Field label={t("Nom affiché")} hint={t("Ce que verront tes amis TekConnect. Pas de mot de passe : une clé reste sur cet ordinateur.")}>
          <Input value={name} maxLength={40} autoFocus onChange={(e) => setName(e.target.value)} placeholder={t("Ton prénom")} />
        </Field>
        {problem && <p className="text-xs text-warn">{problem}</p>}
        {create.error && <ErrorNote>{asAppError(create.error).message}</ErrorNote>}
        <div>
          <Button variant="primary" type="submit" icon={<UserPlus className="size-3.5" />} busy={create.isPending} disabled={!!problem || !name.trim()} disabledReason={problem ?? t("Choisis un nom affiché.")}>
            {t("Créer mon compte")}
          </Button>
        </div>
      </form>
      <div className="flex flex-wrap gap-2 border-t border-line pt-3">
        <Button size="sm" variant="ghost" onClick={() => setDialog("recover")}>
          {t("J'ai un kit de récupération")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setDialog("join")}>
          {t("Lier à un compte existant")}
        </Button>
      </div>
      {dialog === "recover" && <RecoverDialog server={server} onClose={() => setDialog(null)} />}
      {dialog === "join" && <JoinDialog onClose={() => setDialog(null)} />}
    </div>
  );
}

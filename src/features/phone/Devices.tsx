// The devices paired with this account: name, state, last activity, last sync, and "Déconnecter"
// (a revocation, with its consequence in plain words before the click).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Laptop, Smartphone } from "lucide-react";
import { useState } from "react";
import { Button, Dot, ErrorNote, Notice, Section } from "../../components/ui";
import { api, asAppError, type CloudDevice, type CloudStatus } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { t } from "../../lib/i18n";
import { deviceState } from "../../lib/phone";
import { useUi } from "../../lib/store";

export function Devices({ status }: { status: CloudStatus }) {
  const devices = useQuery({ queryKey: ["cloud", "devices"], queryFn: api.cloudDevices, retry: false });
  const [revoked, setRevoked] = useState<string | null>(null);
  const others = (devices.data ?? []).filter((d) => !d.current).sort((a, b) => Number(b.kind === "mobile") - Number(a.kind === "mobile"));
  const lastSync = Math.max(0, ...status.categories.map((c) => c.lastSync ?? 0));
  return (
    <Section title={t("Appareils associés")} meta={others.length ? String(others.length) : undefined}>
      {revoked && (
        <Notice tone="ok" icon={<Check />} className="mt-3" action={<Button size="sm" variant="ghost" onClick={() => setRevoked(null)}>{t("Fermer")}</Button>}>
          {t("« {name} » est déconnecté. Il n'a plus accès à rien.", { name: revoked })}
        </Notice>
      )}
      {devices.error && <ErrorNote>{asAppError(devices.error).message}</ErrorNote>}
      {devices.data && others.length === 0 && !revoked && <p className="py-4 text-sm text-faint">{t("Aucun appareil associé. Un téléphone lit tes copies, sans pouvoir rien modifier.")}</p>}
      <ul className="divide-y divide-line">
        {others.map((d) => (
          <DeviceRow key={d.id} device={d} lastSync={lastSync} ignored={status.untrusted} onRevoked={setRevoked} />
        ))}
      </ul>
      {status.untrusted.length > 0 && (
        <Notice tone="warn" className="mt-2">
          <strong>{t("Appareils ignorés : {list}.", { list: status.untrusted.join(", ") })}</strong> {t("Le serveur les annonce, mais aucun ordinateur de ton compte ne les a signés. Ils ne reçoivent jamais ta clé de données. Si tu ne les connais pas, le serveur a peut-être été modifié.")}
        </Notice>
      )}
    </Section>
  );
}

function DeviceRow({ device: d, lastSync, ignored, onRevoked }: { device: CloudDevice; lastSync: number; ignored: string[]; onRevoked: (name: string) => void }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const [sure, setSure] = useState(false);
  const revoke = useMutation({
    mutationFn: () => api.cloudRevoke(d.id),
    onSuccess: (r) => {
      void qc.invalidateQueries({ queryKey: ["cloud"] });
      onRevoked(d.name);
      if (r.ignored.length) toast({ kind: "error", title: t("Appareils ignorés"), detail: t("Faute de signature valide dans le journal des appareils : {list}.", { list: r.ignored.join(", ") }) });
    },
  });
  const Icon = d.kind === "mobile" ? Smartphone : Laptop;
  const state = deviceState(d.name, ignored, d.lastSeenAt);
  return (
    <li className="py-3">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <Icon className="size-5 shrink-0 text-faint" />
        <div className="min-w-0 flex-1 basis-48">
          <p className="truncate text-sm font-medium text-fg">{d.name}</p>
          <p className="text-xs text-faint">
            {d.lastSeenAt ? t("Dernière activité {when}", { when: timeAgo(d.lastSeenAt) }) : t("Associé {when}", { when: timeAgo(d.createdAt) })}
            {d.kind === "mobile" && lastSync > 0 && <> · {t("Synchro {when}", { when: timeAgo(lastSync) })}</>}
            {d.kind === "mobile" && d.presenceRead && <> · {t("voit la présence")}</>}
          </p>
        </div>
        <Dot tone={state === "active" ? "ok" : state === "ignored" ? "warn" : "neutral"}>{state === "active" ? t("Actif") : state === "ignored" ? t("Ignoré") : t("Inactif")}</Dot>
        {!sure && (
          <Button size="sm" variant="ghost" onClick={() => setSure(true)}>
            {t("Déconnecter")}
          </Button>
        )}
      </div>
      {sure && (
        <div className="mt-2 flex flex-wrap items-center gap-2 rounded-(--btn-radius) bg-danger/10 px-3 py-2">
          <span className="mr-auto max-w-[60ch] text-xs text-danger">{t("Il perd l'accès tout de suite. Ensuite la clé de données change et tes copies sont renvoyées aux autres appareils.")}</span>
          <Button size="sm" variant="danger" busy={revoke.isPending} onClick={() => revoke.mutate()}>
            {t("Déconnecter")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setSure(false)}>
            {t("Garder")}
          </Button>
        </div>
      )}
      {revoke.error && <ErrorNote>{asAppError(revoke.error).message}</ErrorNote>}
    </li>
  );
}

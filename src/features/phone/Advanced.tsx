// "Avancé", folded: the fingerprint of the phone's page, a test of the served page, the version
// of each copy, the masked fields, "sync now" and deleting every remote copy.
import { useMutation } from "@tanstack/react-query";
import { ChevronRight, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { Button, cn, ErrorNote } from "../../components/ui";
import { api, asAppError, type CloudStatus } from "../../lib/api";
import { CATEGORY_INFO, CATEGORY_ORDER } from "../../lib/cloud";
import { timeAgo } from "../../lib/format";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { ShellRow } from "../cloud/MobileParts";

export function Advanced({ status }: { status: CloudStatus }) {
  const toast = useUi((s) => s.toast);
  const [open, setOpen] = useState(false);
  const [wipeAll, setWipeAll] = useState(false);
  const sync = useMutation({
    mutationFn: api.cloudSyncNow,
    onSuccess: (r) => toast({ kind: r.failed.length ? "error" : "ok", title: r.failed.length ? t("Synchro incomplète") : t("Copies envoyées"), detail: r.masked ? t("{n} champ(s) masqué(s) par le garde de sortie.", { n: r.masked }) : undefined }),
  });
  const wipe = useMutation({ mutationFn: () => api.cloudDeleteRemote(null), onSuccess: () => (setWipeAll(false), toast({ kind: "ok", title: t("Copies distantes supprimées"), detail: t("Le serveur n'en a plus aucune (vérifié).") })) });
  const last = Math.max(0, ...status.categories.map((c) => c.lastSync ?? 0));
  return (
    <section>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex min-h-8 w-full items-center gap-2 border-b border-line pb-1.5 text-left text-sm font-semibold text-fg">
        <ChevronRight className={cn("size-4 text-faint transition-transform duration-(--dur-fast)", open && "rotate-90")} />
        {t("Avancé")}
      </button>
      {open && (
        <div className="anim-fade flex flex-col divide-y divide-line">
          <div className="grid grid-cols-1 gap-x-6 gap-y-1 py-3 @3xl:grid-cols-[14rem_1fr]">
            <span className="text-sm text-fg">{t("Page web du téléphone")}</span>
            {status.shell ? <ShellRow shell={status.shell} signedIn={status.signedIn} /> : <span className="text-sm text-muted">{t("Pas encore publiée dans cette alpha. Sa version et son empreinte SHA-256 s'afficheront ici, pour les comparer avec celles du téléphone.")}</span>}
          </div>
          <div className="grid grid-cols-1 gap-x-6 gap-y-1 py-3 @3xl:grid-cols-[14rem_1fr]">
            <span className="text-sm text-fg">{t("Version des copies")}</span>
            <ul className="flex flex-col gap-0.5 text-sm text-muted">
              {CATEGORY_ORDER.map((id) => {
                const c = status.categories.find((x) => x.id === id);
                return (
                  <li key={id} className="flex flex-wrap gap-x-3">
                    <span className="w-44 text-fg">{CATEGORY_INFO[id].label}</span>
                    <span className="tabular-nums">{c?.enabled ? t("v{v} · {when}", { v: c.version, when: c.lastSync ? timeAgo(c.lastSync) : "—" }) : t("désactivée")}</span>
                    {c?.enabled && c.masked > 0 && <span className="text-xs text-warn">{c.masked === 1 ? t("1 champ masqué") : t("{n} champs masqués", { n: c.masked })}</span>}
                  </li>
                );
              })}
            </ul>
          </div>
          <div className="flex flex-wrap items-center gap-3 py-3">
            <span className="mr-auto text-sm text-muted">{last ? t("Dernière synchro {when} · toutes les 15 min tant qu'une catégorie est active", { when: timeAgo(last) }) : t("Aucune copie envoyée pour l'instant.")}</span>
            <Button size="sm" icon={<RefreshCw className="size-3.5" />} busy={sync.isPending} disabled={!status.categories.some((c) => c.enabled)} disabledReason={t("Active d'abord une catégorie.")} onClick={() => sync.mutate()}>
              {t("Synchroniser maintenant")}
            </Button>
          </div>
          <div className={cn("flex flex-wrap items-center gap-2 py-3", wipeAll && "bg-danger/10 px-3")}>
            {wipeAll ? (
              <>
                <span className="mr-auto text-xs text-danger">{t("Supprimer toutes les copies du serveur ? Les catégories actives seront renvoyées à la prochaine synchro.")}</span>
                <Button size="sm" variant="danger" busy={wipe.isPending} onClick={() => wipe.mutate()}>
                  {t("Tout supprimer")}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setWipeAll(false)}>
                  {t("Annuler")}
                </Button>
              </>
            ) : (
              <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => setWipeAll(true)}>
                {t("Supprimer toutes les copies distantes…")}
              </Button>
            )}
          </div>
          {(sync.error || wipe.error) && <ErrorNote>{asAppError(sync.error ?? wipe.error).message}</ErrorNote>}
        </div>
      )}
    </section>
  );
}

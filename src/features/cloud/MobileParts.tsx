// The pieces of Mobile Sync that Phone shows: the switch, the categories with their "stop"
// choice, and the test of the page the server serves. They lived in Settings › Confidentialité.
import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { Button, cn, Dot, ErrorNote, Tag } from "../../components/ui";
import { api, asAppError, type CloudCategory, type CloudStatus } from "../../lib/api";
import { CATEGORY_INFO, type CloudCategoryId } from "../../lib/cloud";
import { timeAgo } from "../../lib/format";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

export function Switch({ on, onChange, disabled, disabledReason, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; disabledReason?: string | null; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      title={disabled && disabledReason ? disabledReason : undefined}
      onClick={() => onChange(!on)}
      className={cn("relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors duration-150 disabled:cursor-not-allowed disabled:opacity-50", on ? "border-accent bg-accent" : "border-line-strong bg-ink/8")}
    >
      <span aria-hidden className={cn("absolute size-3.5 rounded-full transition-transform duration-150", on ? "translate-x-4.5 bg-bg" : "translate-x-0.5 bg-faint")} />
    </button>
  );
}

/** The categories, as switches. Turning one off asks "stop and delete the copy" or "stop only". */
/** `brief`: label and switch only, the description opens with `details`. */
export function CategoryList({ status, ids, details, brief }: { status: CloudStatus; ids: CloudCategoryId[]; details?: boolean; brief?: boolean }) {
  const toast = useUi((s) => s.toast);
  const [stopping, setStopping] = useState<string | null>(null);
  const set = useMutation({
    mutationFn: ({ id, on, del }: { id: string; on: boolean; del: boolean }) => api.cloudSetCategory(id, on, del),
    onSuccess: (_, v) => {
      setStopping(null);
      if (!v.on) toast({ kind: "ok", title: t("Synchro arrêtée"), detail: v.del ? t("La copie distante est supprimée, et sa suppression vérifiée.") : t("La dernière copie reste sur le serveur, chiffrée.") });
    },
  });
  return (
    <>
      <ul className="divide-y divide-line">
        {ids.map((id) => {
          const c = status.categories.find((x) => x.id === id) ?? ({ id, enabled: false, version: 0, lastSync: null, masked: 0 } as CloudCategory);
          return (
            <CategoryRow
              key={id}
              cat={c}
              details={!!details}
              brief={!!brief}
              stopping={stopping === id}
              busy={set.isPending && set.variables?.id === id}
              onToggle={(on) => (on ? set.mutate({ id, on, del: false }) : setStopping(id))}
              onStop={(del) => set.mutate({ id, on: false, del })}
              onCancel={() => setStopping(null)}
            />
          );
        })}
      </ul>
      {set.error && <ErrorNote>{asAppError(set.error).message}</ErrorNote>}
    </>
  );
}

function CategoryRow({ cat, details, brief, stopping, busy, onToggle, onStop, onCancel }: { cat: CloudCategory; details: boolean; brief: boolean; stopping: boolean; busy: boolean; onToggle: (on: boolean) => void; onStop: (deleteRemote: boolean) => void; onCancel: () => void }) {
  const info = CATEGORY_INFO[cat.id];
  return (
    <li className={cn(brief && !details ? "py-2" : "py-2.5", stopping && "bg-ink/3")}>
      <div className="flex items-start gap-3">
        <Switch on={cat.enabled} onChange={onToggle} disabled={busy} label={info.label} />
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-baseline gap-x-3 text-sm text-fg">
            {info.label}
            {details && cat.enabled && cat.lastSync && <Tag>{t("{when} · v{v}", { when: timeAgo(cat.lastSync), v: cat.version })}</Tag>}
            {details && cat.enabled && cat.masked > 0 && (
              <span className="text-xs text-warn" title={t("Un titre contenait un chemin, un lien ou un jeton : il est remplacé par ••• dans la copie.")}>
                {cat.masked === 1 ? t("1 champ masqué") : t("{n} champs masqués", { n: cat.masked })}
              </span>
            )}
          </p>
          {(!brief || details) && <p className="text-sm text-muted">{info.sends}</p>}
          {details && <p className="text-xs text-faint">{info.never}</p>}
        </div>
      </div>
      {stopping && (
        <div className="mt-2 flex flex-wrap items-center gap-2 pl-12">
          <span className="mr-auto text-xs text-muted">{t("Arrêter « {name} ». Supprimer aussi la copie gardée sur le serveur ?", { name: info.label })}</span>
          <Button size="sm" variant="danger" busy={busy} onClick={() => onStop(true)}>
            {t("Arrêter et supprimer la copie")}
          </Button>
          <Button size="sm" busy={busy} onClick={() => onStop(false)}>
            {t("Arrêter seulement")}
          </Button>
          <Button size="sm" variant="ghost" onClick={onCancel}>
            {t("Annuler")}
          </Button>
        </div>
      )}
    </li>
  );
}

/** The phone's page of this build, and a test of the one the server really serves. */
export function ShellRow({ shell, signedIn }: { shell: { version: string; sha256: string }; signedIn: boolean }) {
  const check = useMutation({ mutationFn: api.cloudShellCheck });
  const r = check.data;
  return (
    <span className="text-sm text-muted">
      {t("Version {v}, empreinte", { v: shell.version })} <span className="selectable font-mono text-xs break-all">{shell.sha256}</span>
      <span className="mt-1 flex flex-wrap items-center gap-3">
        <Button size="sm" variant="ghost" busy={check.isPending} disabled={!signedIn} disabledReason={t("Crée d'abord ton compte TekConnect.")} onClick={() => check.mutate()}>
          {t("Tester la page servie")}
        </Button>
        {r && !r.published && <Dot tone="neutral">{t("Ce serveur ne publie pas de page pour le téléphone.")}</Dot>}
        {r && r.published && r.matches && <Dot tone="ok">{t("Le serveur sert exactement cette page.")}</Dot>}
        {r && r.published && !r.matches && <Dot tone="danger">{t("Page différente ({n} fichier(s)) : n'associe pas de téléphone tant que ce n'est pas expliqué.", { n: r.differing.length })}</Dot>}
      </span>
      {check.error && <ErrorNote>{asAppError(check.error).message}</ErrorNote>}
      <span className="block text-xs text-faint">{t("TekBoard compare chaque fichier que le serveur envoie au téléphone avec cette version. Un serveur modifié pourrait voler ta clé de données par cette page.")}</span>
    </span>
  );
}

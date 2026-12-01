// Settings → Mises à jour, in TekBoard Dev: Dev never updates itself (it is rebuilt from the
// sources), so the card shows what this copy is instead: channel, compiled experiments and the
// folders and names it keeps apart from the release.
import { FolderOpen } from "lucide-react";
import { Badge, Button, Card, CardTitle } from "../../components/ui";
import { api } from "../../lib/api";
import type { AppChannel } from "../../lib/channel";
import { t } from "../../lib/i18n";

const FEATURE: Record<string, string> = { cloud: t("Phone et TekConnect distant"), "my-write": t("Inscriptions MY Epitech") };

export function DevChannelCard({ ch }: { ch: AppChannel }) {
  const rows: Array<[string, string]> = [
    [t("Identifiant"), ch.identifier],
    [t("Données"), ch.dataDir],
    [t("Cache"), ch.cacheDir],
    [t("Dossier d'exécution"), ch.runtimeDir],
    [t("Service réseau local"), ch.lanService],
    [t("Liens"), `${ch.linkScheme}://`],
  ];
  return (
    <Card>
      <CardTitle right={<Badge>{t("Dev {v}", { v: ch.version })}</Badge>}>{t("TekBoard Dev")}</CardTitle>
      <div className="flex flex-col gap-4 p-4">
        <p className="text-sm text-muted">{t("Version de développement : elle ne se met jamais à jour seule et ne touche pas aux données de TekBoard. Recompile-la avec {cmd}.", { cmd: "npm run dev:install" })}</p>
        <div className="flex flex-wrap gap-1.5">
          {ch.features.length === 0 ? <Badge>{t("Aucune expérience compilée")}</Badge> : ch.features.map((f) => <Badge key={f}>{FEATURE[f] ?? f}</Badge>)}
        </div>
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
          {rows.map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="text-muted">{k}</dt>
              <dd className="truncate font-mono text-xs leading-5 text-fg" title={v}>
                {v}
              </dd>
            </div>
          ))}
        </dl>
        <div>
          <Button size="sm" variant="ghost" icon={<FolderOpen className="size-3.5" />} onClick={() => void api.dataOpen("data")}>
            {t("Ouvrir le dossier des données")}
          </Button>
        </div>
      </div>
    </Card>
  );
}

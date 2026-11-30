// TekShare transfers: offers to answer, transfers in progress, received resources to put
// away (in the "Reçu" card, `Received.tsx`), and the history. "Partager…" opens the share
// sheet on its picker of TekBoard items.
import { useQuery } from "@tanstack/react-query";
import { ArrowDownLeft, ArrowUpRight, Check, Inbox, Send, Trash2, X } from "lucide-react";
import { api, asAppError, type Transfer } from "../../lib/api";
import { useUi } from "../../lib/store";
import { formatBytes, timeAgo } from "../../lib/format";
import { ACTIVE, KIND_LABEL, percent, STATUS_LABEL } from "../../lib/share";
import { Badge, Button, Card, CardTitle, IconButton } from "../../components/ui";
import { t } from "../../lib/i18n";

export function useTransfers() {
  return useQuery({ queryKey: ["tekshare"], queryFn: api.shareList, staleTime: 2000 });
}

export function Transfers() {
  const list = useTransfers();
  const openReceived = useUi((s) => s.openReceived);
  const all = list.data ?? [];
  const pending = all.filter((x) => x.direction === "in" && (x.status === "offered" || x.status === "received"));
  const rest = all.filter((x) => !pending.includes(x));
  return (
    <Card>
      <CardTitle
        right={
          <Button size="sm" icon={<Send className="size-3.5" />} onClick={() => useUi.getState().openSharePicker()}>
            {t("Partager…")}
          </Button>
        }
      >
        <Inbox className="size-4 text-faint" /> TekShare
      </CardTitle>
      {all.length === 0 ? (
        <p className="px-4 py-6 text-center text-sm text-muted">{t("Rien d'échangé pour l'instant. « Partager » existe aussi dans le Playground, l'Arena, les bibliothèques, les modèles, les prompts, les tests et le menu des projets.")}</p>
      ) : (
        <ul className="divide-y divide-ink/5">
          {[...pending, ...rest].slice(0, 60).map((x) => (
            <TransferRow key={x.id} x={x} onOpen={() => openReceived(x.id)} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function TransferRow({ x, onOpen }: { x: Transfer; onOpen: () => void }) {
  const toast = useUi((s) => s.toast);
  const err = (e: unknown) => toast({ kind: "error", title: "TekShare", detail: asAppError(e).message });
  const moving = x.status === "sending" || x.status === "receiving";
  return (
    <li className="flex items-center gap-3 px-4 py-2.5">
      {x.direction === "in" ? <ArrowDownLeft className="size-4 shrink-0 text-info" /> : <ArrowUpRight className="size-4 shrink-0 text-faint" />}
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm text-fg">
          {x.title} <span className="text-xs text-faint">· {KIND_LABEL[x.kind] ?? x.kind}</span>
        </p>
        <p className="truncate text-xs text-faint">
          {x.direction === "in" ? t("de {n}", { n: x.peerNick }) : t("à {n}", { n: x.peerNick })} · {formatBytes(x.size)} · {timeAgo(x.createdAt)}
          {x.school && <span className="ml-2 text-warn">{t("projet de l'école")}</span>}
          {x.detail && <span className="ml-2">{x.detail}</span>}
        </p>
        {moving && (
          <span className="mt-1 block h-1 overflow-hidden rounded bg-ink/5">
            <span className="block h-1 bg-accent transition-all" style={{ width: `${percent(x)}%` }} />
          </span>
        )}
      </div>
      <Badge tone={x.status === "failed" ? "danger" : x.status === "received" || x.status === "offered" ? "info" : x.status === "imported" || x.status === "sent" ? "ok" : "neutral"}>{x.direction === "in" && x.status === "offered" ? t("Nouvelle offre") : STATUS_LABEL[x.status]}</Badge>
      {x.direction === "in" && x.status === "offered" && (
        <>
          <Button size="sm" icon={<Check className="size-3.5" />} onClick={() => void api.shareAnswer(x.id, true).catch(err)}>
            {t("Accepter")}
          </Button>
          <Button size="sm" variant="ghost" icon={<X className="size-3.5" />} onClick={() => void api.shareAnswer(x.id, false).catch(err)}>
            {t("Refuser")}
          </Button>
        </>
      )}
      {x.direction === "in" && (x.status === "received" || x.status === "imported") && (
        <Button size="sm" variant={x.status === "received" ? "secondary" : "ghost"} onClick={onOpen}>
          {x.status === "received" ? t("Ranger…") : t("Ouvrir…")}
        </Button>
      )}
      {ACTIVE.includes(x.status) ? (
        <IconButton label={t("Annuler")} onClick={() => void api.shareCancel(x.id).catch(err)}>
          <X className="size-3.5" />
        </IconButton>
      ) : (
        <IconButton label={t("Retirer de l'historique")} onClick={() => void api.shareForget(x.id).catch(err)}>
          <Trash2 className="size-3.5" />
        </IconButton>
      )}
    </li>
  );
}

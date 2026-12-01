// TekConnect invitations: the ticket you send (link to copy, TekBoard link, safety code) and
// the one you receive (who invites, what for, the safety code checked against the link, join).
// A ticket is printed like a slip from the print shop: the stub under the perforation holds
// the safety code, the thing to compare out loud.
import { useMutation, useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { Link2, ShieldAlert, ShieldCheck, UserPlus } from "lucide-react";
import { useEffect, type ReactNode } from "react";
import { CopyButton } from "../../components/CopyButton";
import { Modal } from "../../components/Modal";
import { Button, Dot, ErrorNote, Spinner } from "../../components/ui";
import { api, asAppError, type CloudInviteCard, type CloudInviteView } from "../../lib/api";
import { expiresIn, INVITE_KIND, PERMISSION } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { useCloudBus } from "./bus";

function Ticket({ heading, title, message, meta, code, check, children }: { heading: string; title?: string | null; message?: string | null; meta: string[]; code: string; check: ReactNode; children?: ReactNode }) {
  return (
    <div className="overflow-hidden rounded-(--radius-card) border border-line bg-surface">
      <div className="space-y-2 px-5 pt-4 pb-4">
        <h3 className="display text-xl text-fg">{heading}</h3>
        {title && <p className="text-sm font-medium text-fg">{title}</p>}
        {message && <p className="max-w-[60ch] text-sm whitespace-pre-line text-muted">{message}</p>}
        <p className="pt-1 text-xs text-faint">{meta.join(" · ")}</p>
        {children}
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-dashed border-line-strong bg-ink/3 px-5 py-3">
        <span className="text-xs text-faint">{t("Code de sécurité")}</span>
        <span className="selectable font-mono text-sm tracking-wide text-fg tabular-nums">{code}</span>
        <span className="ml-auto">{check}</span>
      </div>
    </div>
  );
}

function permissions(list: string[]): string | null {
  return list.length ? list.map((p) => PERMISSION[p] ?? p).join(", ") : null;
}

/** The invitation you just created, ready to copy. */
export function SentInviteDialog({ card, onClose }: { card: CloudInviteCard | null; onClose: () => void }) {
  if (!card) return null;
  const uses = card.maxUses === 1 ? t("1 utilisation") : t("{n} utilisations", { n: card.maxUses });
  return (
    <Modal open onClose={onClose} title={t("Invitation prête")} description={t("Envoie le lien par le canal de ton choix. Il expire seul ; tu peux aussi le révoquer.")} width="w-[560px]">
      <Ticket
        heading={t("Ton invitation")}
        title={card.title}
        message={card.message}
        meta={[INVITE_KIND[card.kind] ?? card.kind, permissions(card.permissions), t("expire {when}", { when: expiresIn(card.expiresAt) }), uses].filter((x): x is string => !!x)}
        code={card.safetyCode}
        check={<Dot>{t("À comparer avec ton ami")}</Dot>}
      >
        <div className="mt-3 space-y-2">
          <div className="flex items-center gap-2 rounded-(--btn-radius) bg-well px-3 py-2">
            <Link2 className="size-3.5 shrink-0 text-faint" />
            <span className="selectable min-w-0 flex-1 truncate font-mono text-xs" title={card.url}>
              {card.url}
            </span>
            <CopyButton text={card.url} label={t("Copier le lien")} />
          </div>
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
            <span className="min-w-0 flex-1">{t("Ton ami a TekBoard ? Ce lien l'ouvre directement.")}</span>
            <CopyButton text={card.deepLink} label={t("Copier le lien TekBoard")} variant="ghost" />
          </div>
        </div>
      </Ticket>
      <p className="mt-3 text-xs text-faint">{t("La fin du lien (après #) porte l'empreinte de ta clé : TekBoard la compare à celle que donne le serveur, et refuse l'invitation si elles diffèrent. Le serveur ne voit jamais cette partie.")}</p>
    </Modal>
  );
}

function ReceivedTicket({ view, onDone }: { view: CloudInviteView; onDone: () => void }) {
  const toast = useUi((s) => s.toast);
  const link = useCloudBus((s) => s.invite);
  const accept = useMutation({
    mutationFn: () => api.cloudInviteAccept(link ?? view.id),
    onSuccess: (r) => {
      toast({ kind: "ok", title: t("Invitation acceptée"), detail: r.kind === "friend" ? t("Vous êtes maintenant amis sur TekConnect.") : t("L'invitant est prévenu. La jonction se fait ensuite avec Connect, sur le même réseau.") });
      onDone();
    },
  });
  const who = view.inviterName ? t("{name} t'invite", { name: view.inviterName }) : t("On t'invite");
  const uses = view.usesLeft === 1 ? t("1 place restante") : t("{n} places restantes", { n: view.usesLeft });
  return (
    <>
      <Ticket
        heading={who}
        title={view.title}
        message={view.message}
        meta={[INVITE_KIND[view.kind] ?? view.kind, permissions(view.permissions), t("expire {when}", { when: expiresIn(view.expiresAt) }), uses].filter((x): x is string => !!x)}
        code={view.safetyCode}
        check={
          view.verified ? (
            <Dot tone="ok" title={t("L'empreinte du lien correspond à la clé de l'invitant : le serveur ne l'a pas remplacée.")}>
              {t("Vérifié par le lien")}
            </Dot>
          ) : (
            <Dot tone="warn" title={t("Ce lien n'a pas d'empreinte : demande le code à la personne avant de rejoindre.")}>
              {t("Compare ce code avec la personne")}
            </Dot>
          )
        }
      />
      {!view.verified && (
        <p className="mt-3 flex items-start gap-2 text-xs text-warn">
          <ShieldAlert className="mt-0.5 size-3.5 shrink-0" />
          {t("Ce lien ne contient pas l'empreinte de l'invitant. Rejoins seulement si la personne te lit le même code.")}
        </p>
      )}
      <p className="mt-3 flex items-center gap-1.5 text-xs text-faint">
        <ShieldCheck className="size-3.5" />
        {t("Le code de sécurité est calculé ici, à partir de la clé de l'invitant.")}
      </p>
      {accept.error && (
        <div className="mt-3">
          <ErrorNote>{asAppError(accept.error).message}</ErrorNote>
        </div>
      )}
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onDone}>
          {t("Plus tard")}
        </Button>
        <Button variant="primary" icon={<UserPlus className="size-3.5" />} busy={accept.isPending} onClick={() => accept.mutate()}>
          {t("Rejoindre")}
        </Button>
      </div>
    </>
  );
}

/** Mounted once: opens the received invitation, from a `tekboard://` link or a paste. */
export function InviteHost() {
  const link = useCloudBus((s) => s.invite);
  const close = useCloudBus((s) => s.closeInvite);
  useEffect(() => {
    const off = listen<string>("cloud-invite", (e) => useCloudBus.getState().openInvite(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const view = useQuery({ queryKey: ["cloud", "invite", link], queryFn: () => api.cloudInviteOpen(link ?? ""), enabled: !!link, retry: false, staleTime: 0 });
  if (!link) return null;
  return (
    <Modal open onClose={close} title={t("Invitation TekConnect")} width="w-[560px]">
      {view.isPending && (
        <div className="flex items-center gap-2 py-6 text-sm text-muted">
          <Spinner /> {t("Lecture de l'invitation…")}
        </div>
      )}
      {view.error && (
        <div className="space-y-3">
          <ErrorNote>{asAppError(view.error).message}</ErrorNote>
          <div className="flex justify-end">
            <Button variant="ghost" onClick={close}>
              {t("Fermer")}
            </Button>
          </div>
        </div>
      )}
      {view.data && <ReceivedTicket view={view.data} onDone={close} />}
    </Modal>
  );
}

// Settings → Confidentialité: what stays on this computer and what TekConnect sends and why.
// Mobile Sync (encrypted copies for the phone) moved to the Phone section. TekBoard works fully
// without any of it: in a normal build the cloud commands do not exist and the block says so.
import { useMutation, useQuery } from "@tanstack/react-query";
import { ArrowRight, HardDrive, Laptop, Link2, LogOut, ShieldCheck, Smartphone, Trash2, UserPlus } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, type ReactNode } from "react";
import { Button, Card, CardTitle, cn, Dot, ErrorNote, Field, Input, Tag } from "../../components/ui";
import { api, asAppError, type CloudInviteCard, type CloudLive, type CloudStatus } from "../../lib/api";
import { expiresIn, isMissingCommand, liveLabel, looksLikeInvite, serverProblem, STAYS_LOCAL } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useFeature } from "../../lib/channel";
import { useUi } from "../../lib/store";
import { RecoverDialog, RecoveryKitDialog } from "../cloud/AccountDialogs";
import { useCloudBus } from "../cloud/bus";
import { SentInviteDialog } from "../cloud/InviteCard";
import { JoinDialog, PairDialog } from "../cloud/PairDialog";

const STATUS_KEY = ["cloud", "status"];

/** A row "what · why" on a hairline. */
function Row({ what, how, icon }: { what: string; how: string; icon?: ReactNode }) {
  return (
    <li className="grid grid-cols-1 gap-x-6 gap-y-0.5 border-t border-line px-4 py-2.5 first:border-t-0 @3xl:grid-cols-[17rem_1fr]">
      <span className="flex items-center gap-2 text-sm text-fg">
        {icon}
        {what}
      </span>
      <span className="text-sm text-muted">{how}</span>
    </li>
  );
}

export function PrivacyPanel() {
  const status = useQuery({ queryKey: STATUS_KEY, queryFn: api.cloudStatus, retry: false, staleTime: 10_000 });
  const missing = !!status.error && isMissingCommand(status.error);
  return (
    <div className="flex max-w-5xl flex-col gap-4">
      <p className="max-w-[75ch] text-sm text-muted">
        {t("TekBoard fonctionne entièrement sur cet ordinateur. TekConnect (amis, invitations) et le téléphone sont facultatifs : rien ne part tant que tu ne les actives pas.")}
      </p>
      <LocalBlock />
      {status.error && !missing && <ErrorNote>{asAppError(status.error).message}</ErrorNote>}
      <TekConnectBlock status={status.data} missing={missing} />
      {!missing && <PhoneLink />}
    </div>
  );
}

function LocalBlock() {
  return (
    <Card>
      <CardTitle right={<Dot tone="ok">{t("Ne quitte jamais cet ordinateur")}</Dot>}>
        <HardDrive className="size-4 text-faint" />
        {t("Local")}
      </CardTitle>
      <ul>
        {STAYS_LOCAL.map((r) => (
          <Row key={r.what} {...r} />
        ))}
      </ul>
      <p className="flex items-start gap-2 border-t border-line px-4 py-3 text-xs text-faint">
        <ShieldCheck className="mt-px size-3.5 shrink-0" />
        {t("Chaque envoi vers le cloud passe par un garde de sortie : s'il contient le jeton MY, le lien de ton agenda, un cookie, un jeton de connexion ou un chemin de ton ordinateur, il est bloqué et rien ne part.")}
      </p>
    </Card>
  );
}

/** Mobile Sync is managed in Phone now; this is the way there. */
function PhoneLink() {
  const phone = useFeature("cloud");
  if (!phone) return null;
  return (
    <Card>
      <CardTitle>
        <Smartphone className="size-4 text-faint" />
        {t("Téléphone")}
      </CardTitle>
      <div className="flex flex-wrap items-center gap-3 px-4 py-3">
        <p className="mr-auto max-w-[60ch] text-sm text-muted">{t("Association, catégories partagées, appareils et copies : tout se gère dans Phone.")}</p>
        <Button size="sm" icon={<ArrowRight className="size-3.5" />} onClick={() => useUi.getState().setPage("phone")}>
          {t("Gérer dans Phone")}
        </Button>
      </div>
    </Card>
  );
}

function NotIncluded() {
  return <p className="px-4 py-4 text-sm text-muted">{t("Cette version de TekBoard n'inclut pas TekConnect Cloud (alpha privée). Rien ne part d'ici ; Connect, sur ton réseau local, reste disponible.")}</p>;
}

function TekConnectBlock({ status, missing }: { status?: CloudStatus; missing: boolean }) {
  const right = missing ? <Dot>{t("Non inclus")}</Dot> : status?.signedIn ? <Dot tone="ok">{t("Actif sur {server}", { server: status.server?.replace(/^https?:\/\//, "") ?? "" })}</Dot> : <Dot>{t("Désactivé")}</Dot>;
  return (
    <Card>
      <CardTitle right={right}>
        <Link2 className="size-4 text-faint" />
        TekConnect
      </CardTitle>
      {missing ? <NotIncluded /> : !status ? null : status.signedIn ? <Account status={status} /> : <SignUp />}
    </Card>
  );
}

const SENDS: Array<{ what: string; how: string }> = [
  { what: t("Ta clé publique et son empreinte"), how: t("Pour te reconnaître sans mot de passe ni e-mail.") },
  { what: t("Ton nom affiché, le nom de tes appareils"), how: t("Pour que tes amis et toi sachiez qui est qui.") },
  { what: t("Tes amis, demandes, blocages et invitations"), how: t("Le serveur relie les comptes ; il voit qui est ami avec qui.") },
  { what: t("Ta présence quand TekBoard est ouvert"), how: t("Visible de tes amis seulement. « Invisible » apparaît hors ligne.") },
];

function SignUp() {
  const [server, setServer] = useState("https://");
  const [name, setName] = useState("");
  const [kit, setKit] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"recover" | "join" | null>(null);
  const create = useMutation({ mutationFn: () => api.cloudCreate(server.trim(), name.trim()), onSuccess: (r) => setKit(r.recoveryCode) });
  const problem = serverProblem(server);
  return (
    <>
      <p className="px-4 pt-4 text-sm text-muted">{t("Un compte sans mot de passe, pour retrouver tes amis et t'inviter au-delà du réseau local. Voici ce qui part si tu l'actives, et pourquoi :")}</p>
      <ul className="mt-2">
        {SENDS.map((r) => (
          <Row key={r.what} {...r} />
        ))}
      </ul>
      <p className="border-t border-line px-4 py-2.5 text-xs text-faint">{t("Le serveur voit aussi ton adresse IP et tes horaires de connexion. Il ne reçoit jamais tes données d'école en clair.")}</p>
      <form
        className="grid grid-cols-1 items-end gap-3 border-t border-line px-4 py-4 @3xl:grid-cols-[1fr_14rem_auto]"
        onSubmit={(e) => {
          e.preventDefault();
          if (!problem && name.trim()) create.mutate();
        }}
      >
        <Field label={t("Serveur TekConnect")}>
          <Input className="font-mono text-xs" value={server} onChange={(e) => setServer(e.target.value)} />
        </Field>
        <Field label={t("Nom affiché")}>
          <Input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} placeholder={t("Ton prénom")} />
        </Field>
        <Button variant="primary" type="submit" icon={<UserPlus className="size-3.5" />} busy={create.isPending} disabled={!!problem || !name.trim()} disabledReason={problem ?? t("Choisis un nom affiché.")}>
          {t("Créer mon compte")}
        </Button>
      </form>
      {server.length > 8 && problem && <p className="-mt-2 px-4 pb-3 text-xs text-warn">{problem}</p>}
      {create.error && (
        <div className="px-4 pb-4">
          <ErrorNote>{asAppError(create.error).message}</ErrorNote>
        </div>
      )}
      <div className="flex flex-wrap gap-2 border-t border-line px-4 py-3">
        <Button size="sm" variant="ghost" onClick={() => setDialog("recover")}>
          {t("J'ai un kit de récupération")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setDialog("join")}>
          {t("Lier à un compte existant")}
        </Button>
      </div>
      {kit && <RecoveryKitDialog code={kit} onClose={() => setKit(null)} />}
      {dialog === "recover" && <RecoverDialog server={problem ? "" : server} onClose={() => setDialog(null)} />}
      {dialog === "join" && <JoinDialog onClose={() => setDialog(null)} />}
    </>
  );
}

/** The presence WebSocket: connected, connecting, or offline with the next try. */
function LiveRow() {
  const first = useQuery({ queryKey: ["cloud", "presence"], queryFn: api.cloudPresence, retry: false });
  const [live, setLive] = useState<CloudLive | null>(null);
  useEffect(() => {
    const off = listen<CloudLive>("cloud-presence", (e) => setLive(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const l = live ?? first.data;
  if (!l) return null;
  const label = liveLabel(l);
  return (
    <li className="grid grid-cols-1 gap-x-6 gap-y-0.5 border-t border-line px-4 py-2.5 @3xl:grid-cols-[17rem_1fr]">
      <span className="text-sm text-fg">{t("Présence en direct")}</span>
      <span className="flex flex-wrap items-center gap-3">
        <Dot tone={label.tone}>{label.text}</Dot>
        {l.state === "offline" && l.reason && <span className="text-xs text-faint">{l.reason}</span>}
        {l.state !== "offline" && <span className="text-xs text-faint">{t("Un signe toutes les 25 s ; sans réseau, TekBoard réessaie seul, de plus en plus espacé.")}</span>}
      </span>
    </li>
  );
}

function Account({ status }: { status: CloudStatus }) {
  const toast = useUi((s) => s.toast);
  const openInvite = useCloudBus((s) => s.openInvite);
  const openPair = useCloudBus((s) => s.openPair);
  const [card, setCard] = useState<CloudInviteCard | null>(null);
  const [paste, setPaste] = useState("");
  const [confirm, setConfirm] = useState<"leave" | "delete" | null>(null);
  const invites = useQuery({ queryKey: ["cloud", "invites"], queryFn: api.cloudInvites, retry: false });
  const invite = useMutation({ mutationFn: () => api.cloudInviteCreate({ kind: "friend", showName: true, ttlDays: 7, maxUses: 1 }), onSuccess: setCard });
  const revoke = useMutation({ mutationFn: (id: string) => api.cloudInviteRevoke(id) });
  const leave = useMutation({
    mutationFn: () => (confirm === "delete" ? api.cloudDeleteAccount() : api.cloudLeave()),
    onSuccess: () => {
      toast({ kind: "ok", title: confirm === "delete" ? t("Compte TekConnect supprimé") : t("TekConnect quitté sur cet ordinateur"), detail: confirm === "delete" ? t("Le serveur a tout effacé : amis, invitations, appareils et copies.") : t("Ton compte reste sur le serveur.") });
      setConfirm(null);
    },
  });
  const live = (invites.data ?? []).filter((i) => !i.revoked && i.uses < i.maxUses && i.expiresAt > Date.now() / 1000);
  const error = invite.error ?? revoke.error ?? leave.error;
  return (
    <>
      <ul>
        <Row what={t("Nom affiché")} how={status.displayName || "—"} />
        <li className="grid grid-cols-1 gap-x-6 gap-y-0.5 border-t border-line px-4 py-2.5 @3xl:grid-cols-[17rem_1fr]">
          <span className="text-sm text-fg">{t("Ton code de sécurité")}</span>
          <span className="flex flex-wrap items-center gap-3">
            <span className="selectable font-mono text-sm tracking-wide tabular-nums">{status.safetyCode ?? "—"}</span>
            <span className="text-xs text-faint">{t("Tes amis le comparent avec celui de leur invitation.")}</span>
          </span>
        </li>
        <li className="grid grid-cols-1 gap-x-6 gap-y-0.5 border-t border-line px-4 py-2.5 @3xl:grid-cols-[17rem_1fr]">
          <span className="text-sm text-fg">{t("Kit de récupération")}</span>
          <span className="text-sm text-muted">
            {status.hasRecovery ? (
              <Dot tone="ok">{t("Créé avec le compte, montré une seule fois")}</Dot>
            ) : (
              <Dot tone="warn">{t("Aucun sur cet ordinateur lié : garde ton premier ordinateur ou son kit.")}</Dot>
            )}
          </span>
        </li>
        <LiveRow />
      </ul>

      <div className="space-y-3 border-t border-line px-4 py-4">
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" icon={<UserPlus className="size-3.5" />} busy={invite.isPending} onClick={() => invite.mutate()}>
            {t("Inviter un ami")}
          </Button>
          <Button size="sm" icon={<Laptop className="size-3.5" />} onClick={() => openPair("desktop")}>
            {t("Lier un autre ordinateur")}
          </Button>
          <form
            className="flex min-w-64 flex-1 items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (looksLikeInvite(paste)) (openInvite(paste.trim()), setPaste(""));
            }}
          >
            <Input className="min-w-0 flex-1 text-xs" value={paste} onChange={(e) => setPaste(e.target.value)} placeholder={t("Coller une invitation reçue…")} aria-label={t("Invitation reçue")} />
            <Button size="sm" type="submit" disabled={!looksLikeInvite(paste)} disabledReason={paste ? t("Ce n'est pas un lien d'invitation TekConnect.") : t("Colle d'abord le lien.")}>
              {t("Ouvrir")}
            </Button>
          </form>
        </div>
        {live.length > 0 && (
          <ul className="divide-y divide-line border-y border-line">
            {live.map((i) => (
              <li key={i.id} className="flex flex-wrap items-center gap-3 py-1.5 text-sm">
                <span className="min-w-0 flex-1 truncate">{i.title ?? t("Invitation d'ami")}</span>
                <Tag>{t("expire {when}", { when: expiresIn(i.expiresAt) })}</Tag>
                <Button size="sm" variant="ghost" onClick={() => setCard(i)}>
                  {t("Voir")}
                </Button>
                <Button size="sm" variant="ghost" busy={revoke.isPending && revoke.variables === i.id} onClick={() => revoke.mutate(i.id)}>
                  {t("Révoquer")}
                </Button>
              </li>
            ))}
          </ul>
        )}
        {error && <ErrorNote>{asAppError(error).message}</ErrorNote>}
      </div>

      <div className={cn("flex flex-wrap items-center gap-2 border-t border-line px-4 py-3", confirm && "bg-danger/10")}>
        {confirm ? (
          <>
            <span className="mr-auto max-w-[60ch] text-xs text-danger">
              {confirm === "delete"
                ? t("Supprimer le compte efface sur le serveur tes amis, invitations, appareils et copies. C'est définitif.")
                : t("Quitter efface le compte de cet ordinateur. Sans ton kit ou un autre ordinateur lié, tu ne pourras plus y revenir.")}
            </span>
            <Button size="sm" variant="danger" busy={leave.isPending} onClick={() => leave.mutate()}>
              {confirm === "delete" ? t("Supprimer définitivement") : t("Quitter")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirm(null)}>
              {t("Annuler")}
            </Button>
          </>
        ) : (
          <>
            <Button size="sm" variant="ghost" icon={<LogOut className="size-3.5" />} onClick={() => setConfirm("leave")}>
              {t("Quitter TekConnect sur cet ordinateur…")}
            </Button>
            <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => setConfirm("delete")}>
              {t("Supprimer mon compte…")}
            </Button>
          </>
        )}
      </div>
      <SentInviteDialog card={card} onClose={() => setCard(null)} />
    </>
  );
}

/** Mounted with the panel: the pairing dialog, opened from a button or the dev mock. */
export function PairHost() {
  const kind = useCloudBus((s) => s.pair);
  const close = useCloudBus((s) => s.closePair);
  return kind ? <PairDialog kind={kind} onClose={close} /> : null;
}

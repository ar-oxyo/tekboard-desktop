// Settings → Confidentialité: what stays on this computer and what TekConnect sends and why.
// Mobile Sync (encrypted copies for the phone) moved to the Phone section. TekBoard works fully
// without any of it: in a normal build the cloud commands do not exist and the block says so.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowRight, HardDrive, Laptop, Link2, LogOut, ShieldCheck, Smartphone, Trash2, UserPlus } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, type ReactNode } from "react";
import { CopyButton } from "../../components/CopyButton";
import { Button, Card, CardTitle, cn, Dot, ErrorNote, Field, Input, Tag } from "../../components/ui";
import { api, asAppError, type CloudInviteCard, type CloudLive, type CloudStatus } from "../../lib/api";
import { expiresIn, isMissingCommand, liveLabel, looksLikeInvite, serverProblem, STAYS_LOCAL } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useFeature, useIsDev } from "../../lib/channel";
import { useUi } from "../../lib/store";
import { RecoverDialog, RecoveryKitDialog } from "../cloud/AccountDialogs";
import { useCloudBus } from "../cloud/bus";
import { SentInviteDialog } from "../cloud/InviteCard";
import { JoinDialog, PairDialog } from "../cloud/PairDialog";
import { Switch } from "../cloud/MobileParts";
import { CLOUD_KEYS, mutedKinds, setMuted, useCloudLive } from "../connect/social";
import { ShieldQuestion } from "lucide-react";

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
      <p className="flex items-start gap-2 border-t border-line px-4 py-3 text-xs text-faint" title={t("Chaque envoi vers le cloud passe par un garde de sortie : s'il contient le jeton MY, le lien de ton agenda, un cookie, un jeton de connexion ou un chemin de ton ordinateur, il est bloqué et rien ne part.")}>
        <ShieldCheck className="mt-px size-3.5 shrink-0" />
        {t("Un garde de sortie bloque tout envoi qui contiendrait un secret ou un chemin de ton ordinateur.")}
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
      {missing ? <NotIncluded /> : !status ? null : (
        <>
          <Connection />
          {status.signedIn ? <Account status={status} /> : <SignUp />}
        </>
      )}
    </Card>
  );
}

const SERVER_KINDS = [
  { kind: "official" as const, label: () => t("Officiel") },
  { kind: "own" as const, label: () => t("Mon serveur") },
  { kind: "dev" as const, label: () => t("Développement") },
];

/** The switch, the server in use, and the one rule about accounts. */
function Connection() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const dev = useIsDev();
  const live = useCloudLive();
  const servers = useQuery({ queryKey: CLOUD_KEYS.servers, queryFn: api.cloudServers, retry: false, staleTime: 30_000 });
  const enabled = live.data ? live.data.state !== "disabled" : true;
  const refresh = () => void qc.invalidateQueries({ queryKey: ["cloud"] });
  const toggle = useMutation({ mutationFn: (on: boolean) => api.cloudSetEnabled(on), onSuccess: refresh, onError: (e) => toast({ kind: "error", title: "TekConnect", detail: asAppError(e).message }) });
  const use = useMutation({ mutationFn: (origin: string | null) => api.cloudServerUse(origin), onSuccess: refresh, onError: (e) => toast({ kind: "error", title: t("Serveur"), detail: asAppError(e).message }) });
  return (
    <>
      <ul>
        <li className="grid grid-cols-1 items-center gap-x-6 gap-y-0.5 border-t border-line px-4 py-2.5 first:border-t-0 @3xl:grid-cols-[17rem_1fr]">
          <span className="text-sm text-fg">TekConnect</span>
          <span className="flex items-center gap-3">
            <Switch on={enabled} label="TekConnect" disabled={toggle.isPending} onChange={(on) => toggle.mutate(on)} />
            <span className="text-sm text-muted">{enabled ? t("Activé") : t("Désactivé : rien ne part, tes données restent ici.")}</span>
          </span>
        </li>
        <li className="grid grid-cols-1 gap-x-6 gap-y-1 border-t border-line px-4 py-2.5 @3xl:grid-cols-[17rem_1fr]">
          <span className="text-sm text-fg">{t("Serveur")}</span>
          <div role="radiogroup" aria-label={t("Serveur")} className="space-y-1">
            {SERVER_KINDS.filter((k) => k.kind !== "dev" || dev).map(({ kind, label }) => {
              const s = servers.data?.find((x) => x.kind === kind);
              const soon = kind === "official" && !s?.origin;
              const on = !!s?.active;
              return (
                <button key={kind} type="button" role="radio" aria-checked={on} disabled={soon || use.isPending} onClick={() => !on && s && use.mutate(s.origin)} className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-sm hover:bg-ink/5 disabled:cursor-not-allowed disabled:opacity-60">
                  <span aria-hidden className={cn("size-3 shrink-0 rounded-full border", on ? "border-accent bg-accent" : "border-line-strong")} />
                  <span className="text-fg">{label()}</span>
                  <span className={cn("min-w-0 truncate text-xs text-faint", !soon && "font-mono")}>{soon ? t("Bientôt disponible") : (s?.origin.replace(/^https?:\/\//, "") ?? (kind === "own" ? t("adresse à indiquer plus bas") : ""))}</span>
                </button>
              );
            })}
          </div>
        </li>
      </ul>
      <p className="border-t border-line px-4 py-2.5 text-xs text-faint">{t("Un compte appartient à un seul serveur : TekBoard ne fusionne jamais deux comptes, et deux serveurs ne se parlent pas.")}</p>
    </>
  );
}

/** Details nobody needs every day: the fingerprint, key epoch, friends' fingerprints, notifications. */
function Advanced({ status }: { status: CloudStatus }) {
  const friends = useQuery({ queryKey: CLOUD_KEYS.friends, queryFn: api.cloudFriends, retry: false, staleTime: 30_000 });
  const [muted, setLocal] = useState(() => mutedKinds());
  const types = [
    { id: "message", label: t("Nouveaux messages") },
    { id: "social", label: t("Demandes d'amis et changements de clé") },
    { id: "notification", label: t("Fichiers et invitations reçus") },
  ] as const;
  return (
    <details className="group border-t border-line px-4 py-3">
      <summary className="cursor-pointer text-sm text-muted hover:text-fg">{t("Avancé")}</summary>
      <div className="mt-3 space-y-4 text-sm">
        <dl className="grid grid-cols-1 gap-x-6 gap-y-2 @3xl:grid-cols-[17rem_1fr]">
          <dt className="text-fg">{t("Ton empreinte")}</dt>
          <dd className="selectable font-mono text-xs break-all text-muted">{status.safetyCode ?? "—"}</dd>
          <dt className="text-fg">{t("Époque des clés")}</dt>
          <dd className="text-muted tabular-nums">{status.keyEpoch}</dd>
          <dt className="text-fg">{t("Accusés de lecture")}</dt>
          <dd className="text-muted">{t("Activés : tes amis voient « Lu », et toi aussi.")}</dd>
          <dt className="text-fg">{t("Historique")}</dt>
          <dd className="text-muted">{t("Gardé 90 jours sur cet ordinateur, en clair dans un fichier protégé.")}</dd>
          <dt className="text-fg">{t("Visible du serveur")}</dt>
          <dd className="text-muted">{t("Qui écrit à qui et quand, ton avatar, ton activité et ton texte de statut. Jamais le contenu.")}</dd>
        </dl>
        <div>
          <p className="mb-1 text-fg">{t("Notifications")}</p>
          <ul className="space-y-1.5">
            {types.map((k) => (
              <li key={k.id} className="flex items-center gap-3">
                <Switch on={!muted.has(k.id)} label={k.label} onChange={(on) => (setMuted(k.id, !on), setLocal(mutedKinds()))} />
                <span className="text-muted">{k.label}</span>
              </li>
            ))}
          </ul>
          <p className="mt-1.5 text-xs text-faint">{t("En « Ne pas déranger », aucune notification ne s'affiche.")}</p>
        </div>
        {(friends.data ?? []).length > 0 && (
          <div>
            <p className="mb-1 flex items-center gap-1.5 text-fg">
              <ShieldQuestion className="size-3.5 text-faint" />
              {t("Empreintes de tes amis")}
            </p>
            <ul className="divide-y divide-line border-y border-line">
              {(friends.data ?? []).map((f) => (
                <li key={f.accountId} className="flex flex-wrap items-center gap-x-3 py-1.5">
                  <span className="w-28 truncate text-fg">{f.displayName}</span>
                  <span className="selectable min-w-0 flex-1 truncate font-mono text-xs text-muted">{f.fingerprint}</span>
                  <Dot tone={f.keyChanged ? "warn" : f.verified ? "ok" : "neutral"}>{f.keyChanged ? t("Clé changée") : f.verified ? t("Vérifié") : t("Non vérifié")}</Dot>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </details>
  );
}

function SignUp() {
  const [server, setServer] = useState("https://");
  const [name, setName] = useState("");
  const [kit, setKit] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"recover" | "join" | null>(null);
  const create = useMutation({ mutationFn: () => api.cloudCreate(server.trim(), name.trim()), onSuccess: (r) => setKit(r.recoveryCode) });
  const problem = serverProblem(server);
  return (
    <>
      <p className="max-w-[75ch] px-4 pt-4 text-sm text-muted">{t("Un compte sans mot de passe pour retrouver tes amis hors du même Wi-Fi. Le serveur garde ton nom affiché, ta clé publique, tes amis et ta présence ; tes messages sont chiffrés entre vos ordinateurs, et aucune donnée d'école n'est envoyée.")}</p>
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
            {status.safetyCode && <CopyButton text={status.safetyCode} variant="ghost" />}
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

      <Advanced status={status} />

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

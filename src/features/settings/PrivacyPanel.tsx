// Settings → Confidentialité: what stays on this computer, what TekConnect sends and why,
// and Mobile Sync (encrypted copies for the phone). TekBoard works fully without any of it:
// in a normal build the cloud commands do not exist and the two last blocks say so.
import { useMutation, useQuery } from "@tanstack/react-query";
import { HardDrive, Laptop, Link2, LogOut, RefreshCw, ShieldCheck, Smartphone, Trash2, UserPlus } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, type ReactNode } from "react";
import { Button, Card, CardTitle, cn, Dot, ErrorNote, Field, Input, Notice, Tag } from "../../components/ui";
import { api, asAppError, type CloudCategory, type CloudDevice, type CloudInviteCard, type CloudLive, type CloudStatus } from "../../lib/api";
import { CATEGORY_INFO, CATEGORY_ORDER, expiresIn, isMissingCommand, liveLabel, looksLikeInvite, serverProblem, STAYS_LOCAL } from "../../lib/cloud";
import { timeAgo } from "../../lib/format";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { RecoverDialog, RecoveryKitDialog } from "../cloud/AccountDialogs";
import { useCloudBus } from "../cloud/bus";
import { SentInviteDialog } from "../cloud/InviteCard";
import { JoinDialog, PairDialog } from "../cloud/PairDialog";

const STATUS_KEY = ["cloud", "status"];

function Switch({ on, onChange, disabled, disabledReason, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; disabledReason?: string | null; label: string }) {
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
        {t("TekBoard fonctionne entièrement sur cet ordinateur. TekConnect (amis, invitations) et Mobile (tes copies sur le téléphone) sont facultatifs : rien ne part tant que tu ne les actives pas.")}
      </p>
      <LocalBlock />
      {status.error && !missing && <ErrorNote>{asAppError(status.error).message}</ErrorNote>}
      <TekConnectBlock status={status.data} missing={missing} />
      <MobileBlock status={status.data} missing={missing} />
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

/** The phone's page of this build, and a test of the one the server really serves. */
function ShellRow({ shell, signedIn }: { shell: { version: string; sha256: string }; signedIn: boolean }) {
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

function MobileBlock({ status, missing }: { status?: CloudStatus; missing: boolean }) {
  const signedIn = !!status?.signedIn;
  const enabled = status?.categories.filter((c) => c.enabled) ?? [];
  const right = missing ? <Dot>{t("Non inclus")}</Dot> : enabled.length ? <Dot tone="ok">{enabled.length === 1 ? t("1 catégorie active") : t("{n} catégories actives", { n: enabled.length })}</Dot> : <Dot>{t("Tout désactivé")}</Dot>;
  return (
    <Card>
      <CardTitle right={right}>
        <Smartphone className="size-4 text-faint" />
        {t("Mobile")}
      </CardTitle>
      {missing ? <NotIncluded /> : !status ? null : <Mobile status={status} signedIn={signedIn} />}
    </Card>
  );
}

function Mobile({ status, signedIn }: { status: CloudStatus; signedIn: boolean }) {
  const toast = useUi((s) => s.toast);
  const openPair = useCloudBus((s) => s.openPair);
  const [stopping, setStopping] = useState<string | null>(null);
  const [wipeAll, setWipeAll] = useState(false);
  const set = useMutation({
    mutationFn: ({ id, on, del }: { id: string; on: boolean; del: boolean }) => api.cloudSetCategory(id, on, del),
    onSuccess: (_, v) => {
      setStopping(null);
      if (!v.on) toast({ kind: "ok", title: t("Synchro arrêtée"), detail: v.del ? t("La copie distante est supprimée, et sa suppression vérifiée.") : t("La dernière copie reste sur le serveur, chiffrée.") });
    },
  });
  const sync = useMutation({
    mutationFn: api.cloudSyncNow,
    onSuccess: (r) => toast({ kind: r.failed.length ? "error" : "ok", title: r.failed.length ? t("Synchro incomplète") : t("Copies envoyées"), detail: r.masked ? t("{n} champ(s) masqué(s) par le garde de sortie.", { n: r.masked }) : undefined }),
  });
  const wipe = useMutation({ mutationFn: () => api.cloudDeleteRemote(null), onSuccess: () => (setWipeAll(false), toast({ kind: "ok", title: t("Copies distantes supprimées"), detail: t("Le serveur n'en a plus aucune (vérifié).") })) });
  const devices = useQuery({ queryKey: ["cloud", "devices"], queryFn: api.cloudDevices, enabled: signedIn, retry: false });
  const others = (devices.data ?? []).filter((d) => !d.current);
  const last = Math.max(0, ...status.categories.map((c) => c.lastSync ?? 0));
  const error = set.error ?? sync.error ?? wipe.error;
  return (
    <>
      <p className="px-4 pt-4 text-sm text-muted">{t("Pour lire ton agenda et tes tâches sur ton téléphone. Chaque catégorie est chiffrée ici (AES-256-GCM) avant de partir : le serveur ne voit que son nom, sa taille, sa version et sa date. Toutes sont désactivées au départ.")}</p>
      <ul className="mt-3">
        {CATEGORY_ORDER.map((id) => {
          const c = status.categories.find((x) => x.id === id) ?? ({ id, enabled: false, version: 0, lastSync: null, masked: 0 } as CloudCategory);
          return (
            <CategoryRow
              key={id}
              cat={c}
              signedIn={signedIn}
              stopping={stopping === id}
              busy={set.isPending && set.variables?.id === id}
              onToggle={(on) => (on ? set.mutate({ id, on, del: false }) : setStopping(id))}
              onStop={(del) => set.mutate({ id, on: false, del })}
              onCancel={() => setStopping(null)}
            />
          );
        })}
      </ul>
      {error && (
        <div className="px-4 pb-3">
          <ErrorNote>{asAppError(error).message}</ErrorNote>
        </div>
      )}

      {signedIn && (
        <>
          <div className="flex flex-wrap items-center gap-3 border-t border-line px-4 py-3">
            <span className="mr-auto text-sm text-muted">{last ? t("Dernière synchro {when} · toutes les 15 min tant qu'une catégorie est active", { when: timeAgo(last) }) : t("Aucune copie envoyée pour l'instant.")}</span>
            <Button size="sm" icon={<RefreshCw className="size-3.5" />} busy={sync.isPending} disabled={!status.categories.some((c) => c.enabled)} disabledReason={t("Active d'abord une catégorie.")} onClick={() => sync.mutate()}>
              {t("Synchroniser maintenant")}
            </Button>
          </div>

          <div className="border-t border-line px-4 py-4">
            <div className="flex flex-wrap items-center gap-3">
              <p className="mr-auto text-sm font-medium text-fg">{t("Appareils")}</p>
              <Button variant="primary" size="sm" icon={<Smartphone className="size-3.5" />} onClick={() => openPair("mobile")}>
                {t("Associer un téléphone")}
              </Button>
            </div>
            {devices.error && <ErrorNote>{asAppError(devices.error).message}</ErrorNote>}
            <ul className="mt-2 divide-y divide-line">
              <li className="flex items-center gap-3 py-2 text-sm">
                <Laptop className="size-4 shrink-0 text-faint" />
                <span className="min-w-0 flex-1 truncate text-fg">{t("Cet ordinateur")}</span>
                <span className="text-xs text-faint">{t("garde la clé de données")}</span>
              </li>
              {others.map((d) => (
                <DeviceRow key={d.id} device={d} />
              ))}
            </ul>
            {status.untrusted.length > 0 && (
              <Notice tone="warn" className="mt-2">
                <strong>{t("Appareils ignorés : {list}.", { list: status.untrusted.join(", ") })}</strong>{" "}
                {t("Le serveur les annonce, mais aucun ordinateur de ton compte ne les a signés. Ils ne reçoivent jamais ta clé de données. Si tu ne les connais pas, le serveur a peut-être été modifié.")}
              </Notice>
            )}
            {devices.data && others.length === 0 && <p className="mt-2 text-sm text-faint">{t("Aucun autre appareil. Un téléphone associé lit tes copies, sans pouvoir rien modifier.")}</p>}
          </div>
        </>
      )}

      <div className="grid grid-cols-1 gap-x-6 gap-y-1 border-t border-line px-4 py-3 @3xl:grid-cols-[17rem_1fr]">
        <span className="text-sm text-fg">{t("Page web du téléphone")}</span>
        {status.shell ? (
          <ShellRow shell={status.shell} signedIn={!!status.signedIn} />
        ) : (
          <span className="text-sm text-muted">{t("Pas encore publiée dans cette alpha. Sa version et son empreinte SHA-256 s'afficheront ici, pour les comparer avec celles du téléphone.")}</span>
        )}
      </div>

      {signedIn && (
        <div className={cn("flex flex-wrap items-center gap-2 border-t border-line px-4 py-3", wipeAll && "bg-danger/10")}>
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
      )}
    </>
  );
}

function CategoryRow({ cat, signedIn, stopping, busy, onToggle, onStop, onCancel }: { cat: CloudCategory; signedIn: boolean; stopping: boolean; busy: boolean; onToggle: (on: boolean) => void; onStop: (deleteRemote: boolean) => void; onCancel: () => void }) {
  const info = CATEGORY_INFO[cat.id];
  return (
    <li className={cn("border-t border-line px-4 py-3", stopping && "bg-ink/3")}>
      <div className="flex items-start gap-3">
        <Switch on={cat.enabled} onChange={onToggle} disabled={!signedIn || busy} disabledReason={!signedIn ? t("Crée d'abord ton compte TekConnect.") : null} label={info.label} />
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-baseline gap-x-3 text-sm text-fg">
            {info.label}
            {cat.enabled && cat.lastSync && <Tag>{t("{when} · v{v}", { when: timeAgo(cat.lastSync), v: cat.version })}</Tag>}
            {cat.enabled && cat.masked > 0 && (
              <span className="text-xs text-warn" title={t("Un titre contenait un chemin, un lien ou un jeton : il est remplacé par ••• dans la copie.")}>
                {cat.masked === 1 ? t("1 champ masqué") : t("{n} champs masqués", { n: cat.masked })}
              </span>
            )}
          </p>
          <p className="text-sm text-muted">{info.sends}</p>
          <p className="text-xs text-faint">{info.never}</p>
        </div>
      </div>
      {stopping && (
        <div className="mt-3 flex flex-wrap items-center gap-2 pl-12">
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

function DeviceRow({ device: d }: { device: CloudDevice }) {
  const toast = useUi((s) => s.toast);
  const [sure, setSure] = useState(false);
  const revoke = useMutation({
    mutationFn: () => api.cloudRevoke(d.id),
    onSuccess: (r) =>
      toast({
        kind: "ok",
        title: t("« {name} » révoqué", { name: d.name }),
        detail: r.ignored.length ? t("Nouvelle clé envoyée à {n} appareil(s). Ignorés, faute de signature valide dans le journal des appareils : {list}.", { n: r.rewrapped, list: r.ignored.join(", ") }) : t("Nouvelle clé envoyée à {n} appareil(s), copies renvoyées.", { n: r.rewrapped }),
      }),
  });
  const Icon = d.kind === "mobile" ? Smartphone : Laptop;
  return (
    <li className="py-2">
      <div className="flex flex-wrap items-center gap-3 text-sm">
        <Icon className="size-4 shrink-0 text-faint" />
        <span className="min-w-0 flex-1 truncate text-fg">{d.name}</span>
        {d.kind === "mobile" && d.presenceRead && <Tag>{t("voit la présence")}</Tag>}
        <Tag>{d.lastSeenAt ? t("vu {when}", { when: timeAgo(d.lastSeenAt) }) : t("associé {when}", { when: timeAgo(d.createdAt) })}</Tag>
        {!sure && (
          <Button size="sm" variant="ghost" onClick={() => setSure(true)}>
            {t("Révoquer…")}
          </Button>
        )}
      </div>
      {sure && (
        <div className="mt-2 flex flex-wrap items-center gap-2 rounded-(--btn-radius) bg-danger/10 px-3 py-2">
          <span className="mr-auto max-w-[60ch] text-xs text-danger">{t("Il perd l'accès tout de suite. Ensuite la clé de données change et tes copies sont renvoyées aux autres appareils.")}</span>
          <Button size="sm" variant="danger" busy={revoke.isPending} onClick={() => revoke.mutate()}>
            {t("Révoquer")}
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

/** Mounted with the panel: the pairing dialog, opened from a button or the dev mock. */
export function PairHost() {
  const kind = useCloudBus((s) => s.pair);
  const close = useCloudBus((s) => s.closePair);
  return kind ? <PairDialog kind={kind} onClose={close} /> : null;
}

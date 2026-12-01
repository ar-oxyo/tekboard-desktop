// TekConnect remote, the Friends tab's list: you, the requests, then friends online and away.
// A row is the avatar with a presence dot, the name, what they are doing and their status text,
// and an unread badge. The "…" menu holds the actions (file, wave, code, remove, block).
import { inviteFriendOnline } from "../space/OnlineRoom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Ban, FileUp, Hand, Rocket, ShieldCheck, Trash2, Users } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Menu, MenuItem } from "../../components/Menu";
import { Modal } from "../../components/Modal";
import { Badge, Button, cn, EmptyState, ErrorNote, Notice, Spinner } from "../../components/ui";
import { api, asAppError, type CloudFriend, type CloudProfile, type CloudRequests, type ConnectProfile, type ShareCheck } from "../../lib/api";
import { ACTIVITY_LABEL, badgeText, groupFriends, hexOf, presenceTone } from "../../lib/cloud";
import { useIsDev } from "../../lib/channel";
import { formatBytes } from "../../lib/format";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { Avatar } from "./Avatar";
import { CLOUD_KEYS } from "./social";

const SHARE_MAX = 25 * 1024 * 1024;
const DOT: Record<string, string> = { ok: "bg-ok", warn: "bg-warn", danger: "bg-danger", neutral: "bg-faint" };

/** The friend's face with its presence dot (online, away, busy, absent). */
export function FriendAvatar({ name, avatar, id, status, size = 36 }: { name: string; avatar: string; id: string; status?: CloudFriend["status"]; size?: number }) {
  const profile: ConnectProfile = { nick: name, avatar, status: "available" };
  const tone = status ? presenceTone({ status }) : null;
  return (
    <span className="relative inline-flex shrink-0">
      <span className={cn("inline-flex", status === "offline" && "opacity-60")}>
        <Avatar profile={profile} fp={hexOf(id)} size={size} />
      </span>
      {tone && <span aria-hidden className={cn("absolute right-0 bottom-0 size-2.5 rounded-full border-2 border-(--color-surface)", DOT[tone])} />}
    </span>
  );
}

const PRESENCE_WORD: Record<CloudFriend["status"], string> = { online: t("En ligne"), away: t("Absent"), busy: t("Occupé"), offline: t("Hors ligne") };

/** "En train de coder · Corewar jusqu'à minuit": what they do, then what they wrote. */
export function friendLine(f: Pick<CloudFriend, "status" | "activity" | "statusText">): string {
  const what = f.status === "offline" ? PRESENCE_WORD.offline : f.activity ? ACTIVITY_LABEL[f.activity] : PRESENCE_WORD[f.status];
  return f.statusText ? `${what} · ${f.statusText}` : what;
}

type Dialog = { kind: "file" | "code" | "remove" | "block"; friend: CloudFriend } | null;

/** The friend menu and its dialogs: one place for the list rows and the conversation header. */
export function useFriendActions() {
  const toast = useUi((s) => s.toast);
  const qc = useQueryClient();
  const dev = useIsDev();
  const [dialog, setDialog] = useState<Dialog>(null);
  const refresh = () => void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
  const wave = (f: CloudFriend) =>
    api.cloudNudge(f.accountId, "wave").then(
      () => toast({ kind: "ok", title: t("Coucou envoyé à {n}", { n: f.displayName }) }),
      (e) => toast({ kind: "error", title: t("Coucou non envoyé"), detail: asAppError(e).message }),
    );
  const menu = (f: CloudFriend): ReactNode => (
    <Menu label={t("Actions pour {n}", { n: f.displayName })}>
      <MenuItem icon={<FileUp className="size-3.5" />} onSelect={() => setDialog({ kind: "file", friend: f })}>
        {t("Envoyer un fichier")}
      </MenuItem>
      <MenuItem icon={<Hand className="size-3.5" />} onSelect={() => void wave(f)}>
        {t("Coucou")}
      </MenuItem>
      <MenuItem icon={<ShieldCheck className="size-3.5" />} onSelect={() => setDialog({ kind: "code", friend: f })}>
        {t("Vérifier le code")}
      </MenuItem>
      {dev && (
        <MenuItem icon={<Rocket className="size-3.5" />} onSelect={() => void inviteToSpace(f)}>
          {t("Inviter dans mon espace")}
        </MenuItem>
      )}
      <MenuItem icon={<Trash2 className="size-3.5" />} onSelect={() => setDialog({ kind: "remove", friend: f })}>
        {t("Retirer")}
      </MenuItem>
      <MenuItem icon={<Ban className="size-3.5" />} danger onSelect={() => setDialog({ kind: "block", friend: f })}>
        {t("Bloquer")}
      </MenuItem>
    </Menu>
  );
  const inviteToSpace = (f: CloudFriend) =>
    inviteFriendOnline(f).then(
      () => (toast({ kind: "ok", title: t("{n} est invité(e) dans ton espace en ligne", { n: f.displayName }), action: { label: t("Ouvrir TekSpace"), run: () => useUi.getState().setPage("space") } }), undefined),
      (e) => toast({ kind: "error", title: t("Invitation non envoyée"), detail: asAppError(e).message }),
    );
  const verify = (f: CloudFriend) => setDialog({ kind: "code", friend: f });
  const dialogs = dialog && (
    <>
      {dialog.kind === "file" && <SendFileDialog friend={dialog.friend} onClose={() => setDialog(null)} />}
      {dialog.kind === "code" && <VerifyDialog friend={dialog.friend} onClose={() => setDialog(null)} onDone={refresh} />}
      {(dialog.kind === "remove" || dialog.kind === "block") && <ConfirmDialog kind={dialog.kind} friend={dialog.friend} onClose={() => setDialog(null)} onDone={refresh} />}
    </>
  );
  return { menu, verify, dialogs };
}

function VerifyDialog({ friend, onClose, onDone }: { friend: CloudFriend; onClose: () => void; onDone: () => void }) {
  const toast = useUi((s) => s.toast);
  const code = useQuery({ queryKey: ["cloud", "code", friend.accountId], queryFn: () => api.cloudFriendCode(friend.accountId), retry: false, staleTime: 0 });
  const verify = useMutation({
    mutationFn: () => api.cloudFriendVerify(friend.accountId),
    onSuccess: () => {
      toast({ kind: "ok", title: t("Code vérifié avec {n}", { n: friend.displayName }) });
      onDone();
      onClose();
    },
  });
  const changed = friend.keyChanged;
  return (
    <Modal open onClose={onClose} title={t("Vérifier le code de {n}", { n: friend.displayName })} description={changed ? t("Sa clé a changé (nouvel ordinateur, ou compte récupéré). Compare ce code avec celui qu'il voit, de vive voix.") : t("Compare ce code avec celui que voit {n}, de vive voix ou par un autre canal.", { n: friend.displayName })} width="w-[460px]">
      <div className="rounded-(--radius-card) border border-line bg-well px-4 py-5 text-center">
        {code.isPending ? <Spinner /> : <p className="selectable display font-mono text-2xl tracking-wider text-fg tabular-nums">{code.data?.code ?? "—"}</p>}
        {code.data?.verified && !changed && <p className="mt-2 text-xs text-ok">{t("Déjà vérifié")}</p>}
      </div>
      {(code.error || verify.error) && (
        <div className="mt-3">
          <ErrorNote>{asAppError(code.error ?? verify.error).message}</ErrorNote>
        </div>
      )}
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {t("Fermer")}
        </Button>
        <Button variant="primary" icon={<ShieldCheck className="size-3.5" />} busy={verify.isPending} disabled={!code.data} onClick={() => verify.mutate()}>
          {t("Les codes sont identiques")}
        </Button>
      </div>
    </Modal>
  );
}

function ConfirmDialog({ kind, friend, onClose, onDone }: { kind: "remove" | "block"; friend: CloudFriend; onClose: () => void; onDone: () => void }) {
  const toast = useUi((s) => s.toast);
  const run = useMutation({
    mutationFn: () => (kind === "remove" ? api.cloudFriendRemove(friend.accountId) : api.cloudBlock(friend.accountId, true)),
    onSuccess: () => {
      toast({ kind: "ok", title: kind === "remove" ? t("{n} n'est plus dans tes amis", { n: friend.displayName }) : t("{n} est bloqué", { n: friend.displayName }) });
      onDone();
      onClose();
    },
  });
  return (
    <Modal open onClose={onClose} title={kind === "remove" ? t("Retirer {n} ?", { n: friend.displayName }) : t("Bloquer {n} ?", { n: friend.displayName })} description={kind === "remove" ? t("Vos messages en attente sur le serveur sont supprimés. Vous pourrez vous réinviter.") : t("Il ne pourra plus te voir ni t'écrire, et votre conversation sur le serveur est supprimée.")} width="w-[440px]">
      {run.error && <ErrorNote>{asAppError(run.error).message}</ErrorNote>}
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {t("Annuler")}
        </Button>
        <Button variant="danger" busy={run.isPending} onClick={() => run.mutate()}>
          {kind === "remove" ? t("Retirer") : t("Bloquer")}
        </Button>
      </div>
    </Modal>
  );
}

function SendFileDialog({ friend, onClose }: { friend: CloudFriend; onClose: () => void }) {
  const toast = useUi((s) => s.toast);
  const [path, setPath] = useState<string | null>(null);
  const [check, setCheck] = useState<ShareCheck | null>(null);
  const [school, setSchool] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pick = async () => {
    setError(null);
    try {
      const chosen = await openDialog({ multiple: false, directory: false });
      if (typeof chosen !== "string") return;
      setPath(chosen);
      setCheck(await api.shareCheck({ kind: "file", path: chosen }));
    } catch (e) {
      setError(asAppError(e).message);
    }
  };
  const send = useMutation({
    mutationFn: () => api.cloudShareSend(friend.accountId, { kind: "file", path: path ?? "" }, school),
    onSuccess: () => {
      toast({ kind: "ok", title: t("Envoi en cours vers {n}", { n: friend.displayName }), detail: t("Il devra accepter avant de recevoir quoi que ce soit.") });
      onClose();
    },
  });
  const tooBig = !!check && check.bytes > SHARE_MAX;
  const blocked = check?.blocked.length ? check.blocked.join(" ") : tooBig ? t("25 Mio au plus.") : null;
  return (
    <Modal open onClose={onClose} title={t("Envoyer un fichier à {n}", { n: friend.displayName })} description={t("Chiffré avant de partir, 25 Mio au plus. Il l'accepte ou le refuse ; rien ne s'exécute.")} width="w-[480px]">
      <div className="space-y-3">
        <Button icon={<FileUp className="size-3.5" />} onClick={() => void pick()}>
          {path ? t("Choisir un autre fichier") : t("Choisir un fichier")}
        </Button>
        {check && (
          <p className="text-sm text-fg">
            {check.title} <span className="text-faint">· {formatBytes(check.bytes)}</span>
          </p>
        )}
        {check?.school && (
          <label className="flex items-start gap-2 text-sm text-muted">
            <input type="checkbox" className="mt-1" checked={school} onChange={(e) => setSchool(e.target.checked)} />
            <span>{check.school}</span>
          </label>
        )}
        {blocked && <Notice tone="danger">{blocked}</Notice>}
        {(error || send.error) && <ErrorNote>{error ?? asAppError(send.error).message}</ErrorNote>}
      </div>
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {t("Annuler")}
        </Button>
        <Button variant="primary" busy={send.isPending} disabled={!check || !!blocked || (!!check.school && !school)} disabledReason={!check ? t("Choisis d'abord un fichier.") : (blocked ?? t("Confirme la case ci-dessus."))} onClick={() => send.mutate()}>
          {t("Envoyer")}
        </Button>
      </div>
    </Modal>
  );
}

function Row({ f, selected, onSelect, menu }: { f: CloudFriend; selected: boolean; onSelect: () => void; menu: ReactNode }) {
  return (
    <li className={cn("row-hover flex items-center gap-1 rounded-md pr-1", selected && "bg-accent-soft")}>
      <button type="button" onClick={onSelect} aria-current={selected ? "true" : undefined} className="flex min-w-0 flex-1 items-center gap-3 rounded-md px-2 py-2 text-left">
        <FriendAvatar name={f.displayName} avatar={f.avatar} id={f.accountId} status={f.status} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span className={cn("truncate text-sm", f.unread > 0 ? "font-medium text-fg" : "text-fg")}>{f.displayName}</span>
            {f.keyChanged && (
              <span title={t("Sa clé a changé : vérifie le code")} className="text-warn">
                <ShieldCheck className="size-3.5" aria-label={t("Clé changée")} />
              </span>
            )}
            {!f.verified && !f.keyChanged && <span className="shrink-0 text-2xs text-faint">{t("non vérifié")}</span>}
          </span>
          <span className="block truncate text-xs text-faint">{friendLine(f)}</span>
        </span>
        {f.unread > 0 && (
          <Badge tone="accent" title={t("{n} non lu(s)", { n: f.unread })}>
            {badgeText(f.unread)}
          </Badge>
        )}
      </button>
      {menu}
    </li>
  );
}

function Group({ title, list, selected, onSelect, menu }: { title: string; list: CloudFriend[]; selected: string | null; onSelect: (f: CloudFriend) => void; menu: (f: CloudFriend) => ReactNode }) {
  if (list.length === 0) return null;
  return (
    <section>
      <h3 className="px-2 pb-1 text-xs text-faint">
        {title} · {list.length}
      </h3>
      <ul className="space-y-px">
        {list.map((f) => (
          <Row key={f.accountId} f={f} selected={selected === f.accountId} onSelect={() => onSelect(f)} menu={menu(f)} />
        ))}
      </ul>
    </section>
  );
}

function RequestRows({ requests }: { requests: CloudRequests }) {
  const toast = useUi((s) => s.toast);
  const qc = useQueryClient();
  const answer = useMutation({
    mutationFn: (v: { id: string; accept: boolean }) => api.cloudFriendAnswer(v.id, v.accept),
    onSuccess: (_, v) => {
      void qc.invalidateQueries({ queryKey: CLOUD_KEYS.requests });
      void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
      if (v.accept) toast({ kind: "ok", title: t("Nouvel ami ajouté"), detail: t("Compare vos codes quand vous pouvez.") });
    },
    onError: (e) => toast({ kind: "error", title: t("Demande"), detail: asAppError(e).message }),
  });
  if (!requests.incoming.length && !requests.outgoing.length) return null;
  return (
    <section>
      <h3 className="px-2 pb-1 text-xs text-faint">{t("Demandes")}</h3>
      <ul className="space-y-px">
        {requests.incoming.map((r) => (
          <li key={r.id} className="flex items-center gap-3 rounded-md px-2 py-2">
            <FriendAvatar name={r.displayName} avatar={r.avatar} id={r.accountId} />
            <span className="min-w-0 flex-1 truncate text-sm text-fg">{t("{n} veut devenir ton ami", { n: r.displayName })}</span>
            <Button size="sm" busy={answer.isPending && answer.variables?.id === r.id && answer.variables.accept} onClick={() => answer.mutate({ id: r.id, accept: true })}>
              {t("Accepter")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => answer.mutate({ id: r.id, accept: false })}>
              {t("Refuser")}
            </Button>
          </li>
        ))}
        {requests.outgoing.map((r) => (
          <li key={r.id} className="flex items-center gap-3 rounded-md px-2 py-2 opacity-80">
            <FriendAvatar name={r.displayName} avatar={r.avatar} id={r.accountId} />
            <span className="min-w-0 flex-1 truncate text-sm text-muted">{t("Demande envoyée à {n}", { n: r.displayName })}</span>
            <span className="text-xs text-faint">{t("En attente")}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** You: your face, what you do and what you wrote. Opens the profile editor. */
function Me({ me, onEdit }: { me: CloudProfile; onEdit: () => void }) {
  return (
    <button type="button" onClick={onEdit} title={t("Modifier mon profil")} className="row-hover flex w-full items-center gap-3 rounded-md border border-line px-2.5 py-2 text-left">
      <FriendAvatar name={me.displayName} avatar={me.avatar} id="me" status="online" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm text-fg">{me.displayName}</span>
        <span className="block truncate text-xs text-faint">{me.statusText ? `${ACTIVITY_LABEL[me.activity]} · ${me.statusText}` : ACTIVITY_LABEL[me.activity]}</span>
      </span>
      <span className="text-xs text-muted">{t("Modifier")}</span>
    </button>
  );
}

export function Friends({ friends, requests, me, selected, onSelect, onEditMe, menu }: { friends: CloudFriend[]; requests?: CloudRequests; me?: CloudProfile; selected: string | null; onSelect: (f: CloudFriend) => void; onEditMe: () => void; menu: (f: CloudFriend) => ReactNode }) {
  const g = groupFriends(friends);
  const hasRequests = !!requests && requests.incoming.length + requests.outgoing.length > 0;
  return (
    <div className="space-y-4">
      {me && <Me me={me} onEdit={onEditMe} />}
      {requests && <RequestRows requests={requests} />}
      {friends.length === 0 && !hasRequests ? (
        <EmptyState seed="friends" icon={<Users className="size-6" />} title={t("Aucun ami pour l'instant")}>
          {t("Invite quelqu'un avec « Ajouter un ami » : vous pourrez discuter et vous envoyer des fichiers, même hors du même Wi-Fi.")}
        </EmptyState>
      ) : (
        <>
          <Group title={t("En ligne")} list={g.online} selected={selected} onSelect={onSelect} menu={menu} />
          <Group title={t("Hors ligne")} list={g.offline} selected={selected} onSelect={onSelect} menu={menu} />
        </>
      )}
    </div>
  );
}


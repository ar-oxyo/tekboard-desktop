// The online side of TekSpace (Dev channel): open a room, invite a TekConnect friend, join the
// room of a friend who invited you. The server relays; it does not read, and it sees who is there.
import { useEffect } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { Globe, UserPlus } from "lucide-react";
import { create } from "zustand";
import { api, asAppError, type CloudFriend } from "../../lib/api";
import { useFeature, useIsDev } from "../../lib/channel";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { Menu, MenuItem, MenuLabel } from "../../components/Menu";
import { Badge, Button, Card, CardTitle } from "../../components/ui";
import { joinOnline, openOnline, useSpace } from "./client";

export const ONLINE_NOTE = "Salle en ligne expérimentale : le serveur relaie, il ne lit pas le contenu, il voit qui est dans la salle.";

interface Invite {
  accountId: string;
  roomId: string;
}

const useRoomInvites = create<{ list: Invite[]; add: (i: Invite) => void; drop: (roomId: string) => void }>((set) => ({
  list: [],
  add: (i) => set((s) => ({ list: [...s.list.filter((x) => x.roomId !== i.roomId), i] })),
  drop: (roomId) => set((s) => ({ list: s.list.filter((x) => x.roomId !== roomId) })),
}));

const FRIENDS_KEY = ["cloud", "friends"] as const;
const useFriends = (enabled: boolean) => useQuery({ queryKey: FRIENDS_KEY, queryFn: api.cloudFriends, enabled, staleTime: 30_000 });

/** My own identity for a space: the pseudonym and avatar of TekBoard Connect, else the TekConnect name. */
async function me() {
  try {
    const st = await api.connectState();
    return { fp: "", nick: st.profile.nick, avatar: st.profile.avatar, status: st.profile.status };
  } catch {
    const p = await api.cloudProfile();
    return { fp: "", nick: p.displayName, avatar: "", status: "available" };
  }
}

/** Invites a friend into my online room, opening it first when I am not in one. */
export async function inviteFriendOnline(friend: Pick<CloudFriend, "accountId">): Promise<void> {
  const s = useSpace.getState();
  if (s.mode !== "idle" && !(s.online && s.mode === "hosting")) throw new Error(t("Quitte d'abord ton espace actuel."));
  if (!s.online) await openOnline(await me(), "");
  const room = useSpace.getState().space?.id;
  if (!room) throw new Error(t("La salle n'est pas ouverte."));
  await api.cloudRoomInvite(room, friend.accountId);
}

/** In the lobby: open a room, and the invitations received. */
export function OnlineLobbyCard({ profile }: { profile: { nick: string; avatar: string; status: string } }) {
  const dev = useIsDev();
  const cloud = useFeature("cloud");
  const on = dev && cloud;
  const toast = useUi((s) => s.toast);
  const { list, add, drop } = useRoomInvites();
  const friends = useFriends(on);
  useEffect(() => {
    if (!on) return;
    const un = listen<Invite>("cloud-room-invite", (e) => add(e.payload));
    return () => void un.then((f) => f());
  }, [on, add]);
  const open = useMutation({
    mutationFn: () => openOnline({ fp: "", ...profile }, ""),
    onError: (e) => toast({ kind: "error", title: t("Salle non ouverte"), detail: asAppError(e).message }),
  });
  const join = useMutation({
    mutationFn: (i: Invite) => (drop(i.roomId), joinOnline({ fp: "", ...profile }, i.roomId)),
    onError: (e) => toast({ kind: "error", title: t("Salle introuvable"), detail: asAppError(e).message }),
  });
  if (!on) return null;
  const name = (id: string) => friends.data?.find((f) => f.accountId === id)?.displayName ?? t("Un ami");
  return (
    <Card>
      <CardTitle>
        <Globe className="size-4 text-faint" /> {t("Salle en ligne")} <Badge tone="warn">{t("expérimental")}</Badge>
      </CardTitle>
      <div className="space-y-3 px-4 pb-4">
        <p className="text-sm text-muted">{t(ONLINE_NOTE)}</p>
        {list.map((i) => (
          <div key={i.roomId} className="flex items-center gap-3 rounded-md bg-ink/5 px-3 py-2">
            <p className="min-w-0 flex-1 truncate text-sm text-fg">{t("{n} t'invite dans sa salle en ligne", { n: name(i.accountId) })}</p>
            <Button size="sm" variant="primary" busy={join.isPending} onClick={() => join.mutate(i)}>
              {t("Rejoindre")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => drop(i.roomId)}>
              {t("Plus tard")}
            </Button>
          </div>
        ))}
        <Button busy={open.isPending} onClick={() => open.mutate()}>
          {t("Ouvrir en ligne")}
        </Button>
      </div>
    </Card>
  );
}

/** In an online room: invite a friend. */
export function OnlineInviteMenu() {
  const toast = useUi((s) => s.toast);
  const friends = useFriends(true);
  const invite = (f: CloudFriend) =>
    void inviteFriendOnline(f).then(
      () => toast({ kind: "ok", title: t("{n} est invité(e)", { n: f.displayName }) }),
      (e) => toast({ kind: "error", title: "TekSpace", detail: asAppError(e).message }),
    );
  const list = [...(friends.data ?? [])].sort((a, b) => Number(b.status !== "offline") - Number(a.status !== "offline"));
  return (
    <Menu trigger={<Button size="sm" icon={<UserPlus className="size-3.5" />}>{t("Inviter un ami")}</Button>}>
      <MenuLabel>{t("Amis TekConnect")}</MenuLabel>
      {list.length === 0 && <MenuItem disabled>{t("Aucun ami pour l'instant")}</MenuItem>}
      {list.map((f) => (
        <MenuItem key={f.accountId} disabled={f.keyChanged} title={f.keyChanged ? t("Sa clé a changé : vérifie son code d'abord") : undefined} hint={f.status === "offline" ? t("hors ligne") : undefined} onSelect={() => invite(f)}>
          {f.displayName}
        </MenuItem>
      ))}
    </Menu>
  );
}

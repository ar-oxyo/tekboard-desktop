// TekConnect remote on the app side: the cached queries, the events the backend pushes
// (`cloud-message`, `cloud-social`, `cloud-notification`, `cloud-presence`), one toast per
// event (silenced while my activity is "do not disturb"), and the unread count for the sidebar.
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { api, type ChatMessage, type CloudFriend, type CloudLive, type CloudMessageEvent, type CloudNotification, type CloudSocialEvent } from "../../lib/api";
import { mergeMessage, shouldToast, type SocialToastKind } from "../../lib/cloud";
import { useFeature } from "../../lib/channel";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

export const CLOUD_KEYS = {
  live: ["cloud", "live"] as const,
  friends: ["cloud", "friends"] as const,
  requests: ["cloud", "requests"] as const,
  profile: ["cloud", "profile"] as const,
  servers: ["cloud", "servers"] as const,
  messages: (id: string) => ["cloud", "messages", id] as const,
};

/** The conversation on screen, so its own messages do not also pop up as toasts. */
let viewing: string | null = null;
export function setViewing(id: string | null) {
  viewing = id;
}

const MUTED_KEY = "tekboard.cloud.muted";

/** The notification types turned off in Settings › Privacy › Advanced. */
export function mutedKinds(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(MUTED_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

export function setMuted(kind: SocialToastKind, muted: boolean) {
  const s = mutedKinds();
  if (muted) s.add(kind);
  else s.delete(kind);
  try {
    localStorage.setItem(MUTED_KEY, JSON.stringify([...s]));
  } catch {
    /* no storage: the choice lasts until the window closes */
  }
}

export function useCloudLive() {
  const on = useFeature("cloud");
  return useQuery({ queryKey: CLOUD_KEYS.live, queryFn: api.cloudLive, enabled: on, retry: false, staleTime: 30_000 });
}

export function useCloudProfile() {
  const on = useFeature("cloud");
  return useQuery({ queryKey: CLOUD_KEYS.profile, queryFn: () => api.cloudProfileSet({}), enabled: on, retry: false, staleTime: 60_000 });
}

/** Unread messages across friends: the badge on Connect in the sidebar. */
export function useCloudUnread(): number {
  const live = useCloudLive();
  return live.data?.state === "disabled" ? 0 : (live.data?.unread ?? 0);
}

async function myActivity(qc: QueryClient) {
  try {
    return (await qc.ensureQueryData({ queryKey: CLOUD_KEYS.profile, queryFn: () => api.cloudProfileSet({}), staleTime: 60_000 })).activity;
  } catch {
    return null;
  }
}

function nameOf(qc: QueryClient, id: string, fallback?: string): string {
  return qc.getQueryData<CloudFriend[]>(CLOUD_KEYS.friends)?.find((f) => f.accountId === id)?.displayName ?? fallback ?? t("Un ami");
}

const goConnect = () => useUi.getState().setPage("connect");

/** Mounted once in App (only where TekConnect is compiled in). */
export function useSocialEvents() {
  const qc = useQueryClient();
  const on = useFeature("cloud");
  useEffect(() => {
    if (!on) return;
    const toast = async (kind: SocialToastKind, title: string, detail?: string) => {
      if (!shouldToast(await myActivity(qc), kind, mutedKinds())) return;
      useUi.getState().toast({ kind: "info", title, detail, action: { label: t("Voir"), run: goConnect } });
    };
    const offs = [
      listen<CloudMessageEvent>("cloud-message", (e) => {
        const { accountId, message } = e.payload;
        qc.setQueryData<ChatMessage[]>(CLOUD_KEYS.messages(accountId), (list) => (list ? mergeMessage(list, message) : list));
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.live });
        if (!message.mine && message.kind !== "react" && viewing !== accountId) void toast("message", t("{n} t'a écrit", { n: nameOf(qc, accountId) }));
      }),
      listen<CloudSocialEvent>("cloud-social", (e) => {
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.requests });
        const { kind, name } = e.payload;
        if (kind === "request") void toast("social", t("{n} veut devenir ton ami", { n: name }), t("Accepte ou refuse dans Connect."));
        else if (kind === "accepted") void toast("social", t("{n} a accepté ta demande", { n: name }));
        else if (kind === "key-changed") void toast("social", t("La clé de {n} a changé", { n: name }), t("Vérifie le code avant de lui écrire."));
      }),
      listen<CloudNotification>("cloud-notification", (e) => {
        const n = e.payload;
        void qc.invalidateQueries({ queryKey: ["cloud", "notifications"] });
        if (n.kind === "share") void toast("notification", t("{n} te propose un fichier", { n: n.fromName }));
        else if (n.kind === "room") void toast("notification", t("{n} t'invite dans son espace", { n: n.fromName }));
      }),
      listen<CloudLive>("cloud-presence", (e) => {
        qc.setQueryData<CloudLive>(CLOUD_KEYS.live, (old) => ({ ...old, ...e.payload }));
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
      }),
    ];
    return () => offs.forEach((o) => void o.then((f) => f()));
  }, [qc, on]);
}


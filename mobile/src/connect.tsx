// Amis: who is around, from the presence the computer turned on for this phone.
import type { Copies } from "./data";
import { t } from "./i18n";
import type { FriendLive } from "./sync";
import { Empty, ScreenHead, Section, type Chrome } from "./ui";

const STATUS: Record<string, [string, string]> = {
  online: ["ok", "en ligne"],
  away: ["warn", "absent"],
  busy: ["danger", "occupé"],
  offline: ["", "hors ligne"],
  invisible: ["", "hors ligne"],
};

export function ConnectView({ c, friends, chrome }: { c: Copies; friends: FriendLive[] | null; chrome: Chrome }) {
  const dir = new Map((c.presence?.friends ?? []).map((f) => [f.accountId, f.name]));
  const list = (friends ?? []).map((f) => ({ ...f, name: dir.get(f.accountId) ?? t("Ami") }));
  const live = (s: string) => s === "online" || s === "away" || s === "busy";
  list.sort((a, b) => Number(live(b.status)) - Number(live(a.status)) || a.name.localeCompare(b.name));
  const online = list.filter((f) => live(f.status)).length;
  return (
    <>
      <ScreenHead title={t("Amis")} chrome={chrome} />
      <Section title={t("{n} en ligne", { n: online })} count={list.length}>
        {friends === null ? (
          <Empty>{t("La présence n'est pas activée pour ce téléphone.")}</Empty>
        ) : list.length ? (
          <ul class="list">
            {list.map((f) => {
              const [tone, label] = STATUS[f.status] ?? ["", f.status];
              return (
                <li class="line" key={f.accountId}>
                  <span class="avatar" aria-hidden="true">
                    {f.name.slice(0, 1).toUpperCase()}
                    <i class={`dot ${tone}`} />
                  </span>
                  <span class="line-main">
                    <span class="line-title">{f.name}</span>
                  </span>
                  <span class="when quiet">{t(label)}</span>
                </li>
              );
            })}
          </ul>
        ) : (
          <Empty>{t("Aucun ami pour l'instant.")}</Empty>
        )}
      </Section>
      <p class="fresh">{t("Mis à jour à chaque ouverture. Les noms viennent de ton ordinateur, chiffrés.")}</p>
    </>
  );
}

// Development only: TekShare as seen with a few classmates (`?page=connect`). Offers waiting,
// a received note and a received function to put away, sent items, and the TekBoard items
// the share sheet lists. `?open=share` opens the sheet, `?open=share-note` its note editor,
// `?open=received` the "Reçu" card of the received function.
const now = Math.floor(Date.now() / 1000);
const M = 60;
const H = 3600;

export const extraPeers = [
  { fp: "5ac4a0011223344f", short: "5ac4-a001", profile: { nick: "Sacha", avatar: "bear", status: "dnd" }, online: true, discovered: true, trusted: true, blocked: false, addr: "192.168.1.40:47310", app: "1.2.0", since: now - 9 * 86_400, lastSeen: now - 30 },
  { fp: "0a11ce5566778899", short: "0a11-ce55", profile: { nick: "Noah", avatar: "fox", status: "available" }, online: false, discovered: true, trusted: false, blocked: false, addr: "192.168.1.52:47310", app: "1.2.0", since: null, lastSeen: now - 120 },
];

const transfer = (id: string, p: Record<string, unknown>) => ({ id, direction: "in", peer: "f00dbabe00112233", peerNick: "Léo", kind: "note", title: "", size: 0, sha256: "0".repeat(64), status: "received", detail: null, progress: 0, preview: "", files: [], school: null, createdAt: now - H, updatedAt: now - H, ...p });

const STRLEN = `#include <stddef.h>

/* Longueur d'une chaîne, sans compter le zéro final. */
size_t my_strlen(char const *str)
{
    size_t n = 0;

    while (str[n] != '\\0')
        n++;
    return n;
}
`;
const NOTE = `Pour mysudo, penser à :
- relire le PATH avant execve
- tester avec un PATH vide (segfault vu hier)
- tests unitaires : tests/test_path.c`;

export const transfers = [
  transfer("t1", { kind: "cfunction", title: "my_strlen", size: STRLEN.length, status: "received", createdAt: now - 12 * M, files: ["my_strlen.c"] }),
  transfer("t2", { kind: "note", title: "Pistes pour mysudo", size: NOTE.length, status: "offered", peer: "5ac4a0011223344f", peerNick: "Sacha", createdAt: now - 3 * M, files: ["note.md"] }),
  transfer("t3", { direction: "out", kind: "board", title: "Architecture secured", size: 18_400, status: "sent", createdAt: now - 2 * H, files: ["board.tekboard-board"] }),
  transfer("t4", { kind: "template", title: "Projet C (Makefile + tests)", size: 6_200, status: "imported", detail: "Ajouté à tes modèles", createdAt: now - 26 * H, files: ["Makefile", "src/main.c", "tests/test_main.c"] }),
  transfer("t5", { direction: "out", kind: "note", title: "Rappel soutenance", size: 240, status: "declined", peer: "c0ffee0044556677", peerNick: "Inès", createdAt: now - 30 * H }),
];

const opened: Record<string, unknown> = {
  t1: { transfer: transfers[0], manifest: { v: 1, kind: "cfunction", title: "my_strlen", meta: {}, files: ["my_strlen.c"] }, files: [["my_strlen.c", STRLEN.length, STRLEN]], destinations: ["library", "playground", "downloads"] },
  t4: { transfer: transfers[3], manifest: { v: 1, kind: "template", title: "Projet C (Makefile + tests)", meta: {}, files: [] }, files: [["Makefile", 640, "NAME = app\n\nall: $(NAME)\n"], ["src/main.c", 120, "int main(void)\n{\n    return 0;\n}\n"], ["tests/test_main.c", 300, "#include <criterion/criterion.h>\n"]], destinations: ["template", "downloads"] },
};

/** What `share_check` answers for a resource, roughly as the backend would. */
function check(a: Record<string, unknown>) {
  const r = (a.resource ?? {}) as { kind: string; title?: string; text?: string; path?: string; id?: unknown; item?: number };
  if (r.kind === "note" || r.kind === "snippet") return { kind: r.kind, title: r.title ?? "", files: [r.kind === "note" ? "note.md" : "snippet.c"], bytes: (r.text ?? "").length, preview: r.text ?? "", school: null, blocked: [] };
  if (r.kind === "board") return { kind: "board", title: "Architecture secured", files: ["board.tekboard-board"], bytes: 18_400, preview: "", school: null, blocked: [] };
  if (r.kind === "hubFile") return { kind: "file", title: "soutenance-v1.pdf", files: ["soutenance-v1.pdf"], bytes: 1_240_000, preview: "", school: null, blocked: [] };
  if (r.kind === "config") return { kind: "config", title: "Apparence de Camille", files: ["appearance.json"], bytes: 412, preview: '{\n  "design": "aurora",\n  "colorMode": "system"\n}', school: null, blocked: [] };
  if (r.kind === "template") return { kind: "template", title: "Projet C (Makefile + tests)", files: ["Makefile", "src/main.c", "tests/test_main.c", ".env"], bytes: 6_200, preview: "NAME = app\n\nall: $(NAME)\n", school: null, blocked: ["« .env » ressemble à un fichier de secrets : retire-le du modèle pour pouvoir l'envoyer."] };
  if (r.kind === "draft") return { kind: "draft", title: "somme naïve", files: ["main.c"], bytes: 310, preview: "int main(void)\n{\n    long s = 0;\n", school: "mysudo", blocked: [] };
  return { kind: r.kind, title: r.title ?? r.path?.split("/").pop() ?? String(r.id ?? ""), files: ["fichier"], bytes: 2048, preview: "", school: null, blocked: [] };
}

export const shareFixtures: Record<string, unknown> = {
  share_list: transfers,
  share_check: check,
  share_open: (a: Record<string, unknown>) => {
    const o = opened[String(a.id)];
    if (!o) throw { code: "not_found", message: "Transfert introuvable" };
    return o;
  },
  share_offer: (a: Record<string, unknown>) => transfer("t-new", { direction: "out", status: "offered", peer: a.fp, title: "Offre" }),
  share_import: () => ({ detail: "Ajoutée à tes bibliothèques", open: null }),
  templates_list: [
    { id: "c-project", name: "Projet C (Makefile + tests)", description: "", kind: "C", builtin: false, created: "", fileCount: 4, variables: [], path: "" },
    { id: "rapport", name: "Rapport de soutenance", description: "", kind: "Markdown", builtin: false, created: "", fileCount: 1, variables: [], path: "" },
  ],
  prompts_list: [
    { id: "commit", title: "Message de commit", description: "", access: "", expects: "", default: "", vars: [], presets: [{ name: "court", body: "", updatedAt: now, problem: null }], active: "court" },
    { id: "review", title: "Relecture de code", description: "", access: "", expects: "", default: "", vars: [], presets: [], active: null },
  ],
  library_list: [{ id: 1, name: "libmy", path: "/home/student/libs/libmy", createdAt: now - 40 * 86_400 }],
};

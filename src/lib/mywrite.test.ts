import { describe, expect, it } from "vitest";
import apiSource from "./api.ts?raw";
import { myWriteFixtures } from "../dev/myWriteFixture";
import type { MyWriteEvent, MyWriteOutcome, MyWritePreview } from "./api";
import { actionFor, errorText, holdsNoToken, noteText, outcomeText, requestText, seatsLabel, secondsLeft } from "./mywrite";

const base: MyWriteEvent = { id: 1, title: "Kick-off", module: "G-CPE-100", start: "2026-12-01T09:00:00.000Z", end: null, registrations: 10, capacity: 20, seatsLeft: 10, full: false, deadlineHours: null, exam: false, slots: false, registered: false, checkedAt: null };

describe("MY Epitech actions (private alpha)", () => {
  it("offers the opposite of the current state, and nothing for a session with slots", () => {
    expect(actionFor(base).action).toBe("register");
    expect(actionFor({ ...base, registered: true }).action).toBe("unregister");
    expect(actionFor({ ...base, registered: null }).action).toBe("register");
    const slots = actionFor({ ...base, slots: true });
    expect(slots.action).toBeNull();
    expect(slots.reason).toMatch(/créneaux/);
  });

  it("says full or the seats left, and nothing when the site gave no figure", () => {
    expect(seatsLabel({ ...base, full: true, seatsLeft: 0 })).toBe("Complet");
    expect(seatsLabel({ ...base, seatsLeft: 1 })).toBe("1 place libre");
    expect(seatsLabel({ ...base, seatsLeft: null })).toBeNull();
  });

  it("prints the request as it leaves, with the masked token only", () => {
    const text = requestText({ method: "POST", url: "https://my.epitech.eu/api/events/1/registrations", headers: [["Authorization", "Bearer <jeton masqué>"], ["Content-Type", "application/json"]], body: "{}" });
    expect(text).toBe("POST https://my.epitech.eu/api/events/1/registrations\nAuthorization: Bearer <jeton masqué>\nContent-Type: application/json\n\n{}");
    expect(holdsNoToken(text)).toBe(true);
    expect(holdsNoToken("Authorization: Bearer abc.def")).toBe(false);
    expect(holdsNoToken({ x: "eyJhbGciOi.eyJzdWIi.c2ln" })).toBe(false);
  });

  it("words every consequence and every refusal the backend can give", () => {
    const p = { event: { ...base, deadlineHours: 24 } };
    for (const code of ["full", "deadline", "attendance", "unregister_limits", "unregister_final", "exam", "notified"]) expect(noteText(code, p)).not.toBe(code);
    expect(noteText("deadline", p)).toContain("24 h");
    const kinds = ["unauthorized", "forbidden", "not_found", "already", "not_registered", "past", "closed", "forced", "assessed", "not_in_module", "other_session", "full", "rate_limited", "server", "network"];
    const texts = new Set(kinds.map(errorText));
    expect(texts.size).toBe(kinds.length);
    expect(errorText("something new")).toBe("Demande refusée par MY Epitech.");
  });

  it("never calls a dry run a success, and trusts only the state read back", () => {
    const o: MyWriteOutcome = { action: "register", eventId: 1, slotId: null, httpStatus: null, dryRun: true, sent: false, request: { method: "POST", url: "", headers: [], body: "{}" }, error: null, registered: null, checkedAt: null, confirmed: false };
    expect(outcomeText(o)).toMatch(/rien n'a été envoyé/);
    expect(outcomeText({ ...o, dryRun: false, sent: true, confirmed: true, registered: true })).toMatch(/relue/);
    expect(outcomeText({ ...o, dryRun: false, sent: true, error: { kind: "closed", status: 403, serverMessage: null }, registered: false })).toMatch(/fermée/);
    expect(outcomeText({ ...o, dryRun: false, sent: true })).toMatch(/pas pu être relu/);
  });

  it("counts the preview down to zero, never below", () => {
    expect(secondsLeft(1000, 940_000)).toBe(60);
    expect(secondsLeft(1000, 999_500)).toBe(1);
    expect(secondsLeft(1000, 2_000_000)).toBe(0);
  });

  it("the development fixture holds no token, and its dry run sends nothing", () => {
    const params = new URLSearchParams("mywrite=on");
    const status = myWriteFixtures.my_write_status({}, params);
    expect(status.enabled && !status.armed).toBe(true);
    const list = myWriteFixtures.my_write_events({}, params);
    const preview = myWriteFixtures.my_write_prepare({ action: "register", eventId: list.events[0].id }, params) as MyWritePreview;
    expect(preview.dryRun).toBe(true);
    const out = myWriteFixtures.my_write_commit({ nonce: preview.nonce });
    expect(out.sent).toBe(false);
    expect(() => myWriteFixtures.my_write_commit({ nonce: preview.nonce })).toThrow();
    expect(holdsNoToken([status, list, preview, out])).toBe(true);
  });

  it("only the alpha methods reach the write commands, and the AI layer never does", () => {
    const calls = [...apiSource.matchAll(/invoke<[^>]*>\("(my_write_\w+)"/g)].map((m) => m[1]);
    expect(new Set(calls)).toEqual(new Set(["my_write_status", "my_write_set_enabled", "my_write_arm", "my_write_events", "my_write_prepare", "my_write_commit", "my_write_cancel", "my_write_journal", "my_write_journal_clear"]));
    const prereg = [...apiSource.matchAll(/invoke<[^>]*>\("(my_prereg_\w+)"/g)].map((m) => m[1]);
    expect(new Set(prereg)).toEqual(new Set(["my_prereg_list", "my_prereg_prepare", "my_prereg_commit", "my_prereg_cancel", "my_prereg_revoke", "my_prereg_move"]));
    const ai = import.meta.glob(["../features/artix/**/*.{ts,tsx}", "./ai*.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    expect(Object.keys(ai).length).toBeGreaterThan(0);
    for (const [file, src] of Object.entries(ai)) expect(/myWrite|my_write|myPrereg|my_prereg/.test(src), file).toBe(false);
  });
});

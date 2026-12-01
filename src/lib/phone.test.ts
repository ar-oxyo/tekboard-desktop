import { describe, expect, it } from "vitest";
import type { CloudServerCheck, CloudStatus } from "./api";
import { checkAllowsContinue, clock, deviceState, diagnose, hostingOf, INSTALL_COMMAND, OFFICIAL_SERVER, officialAvailable, PAIR_STEPS, pairStepNow, phoneView, privacySummary, secondsLeft, stepStates } from "./phone";

const status = (over: Partial<CloudStatus> = {}): CloudStatus => ({
  signedIn: false,
  server: null,
  displayName: "",
  deviceId: null,
  safetyCode: null,
  hasRecovery: false,
  categories: [
    { id: "agenda", enabled: true, version: 3, lastSync: 10, masked: 0 },
    { id: "projects", enabled: false, version: 0, lastSync: null, masked: 0 },
    { id: "tasks", enabled: true, version: 1, lastSync: 10, masked: 0 },
    { id: "stats", enabled: false, version: 0, lastSync: null, masked: 0 },
    { id: "presence", enabled: false, version: 0, lastSync: null, masked: 0 },
  ],
  devices: [
    { id: "a", name: "Tel", kind: "mobile", pairedAt: 1 },
    { id: "b", name: "PC", kind: "desktop", pairedAt: 1 },
  ],
  keyEpoch: 1,
  shell: null,
  untrusted: [],
  ...over,
});
const base = { feature: true, status: status(), missing: false, choice: null, server: "", stayLocal: false } as const;
const check = (over: Partial<CloudServerCheck>): CloudServerCheck => ({ kind: "ok", httpStatus: null, version: "1", mobilePage: true, latencyMs: 40, ...over });

describe("the official server", () => {
  it("is tekboard.eu, in https; an empty or http address is not available", () => {
    expect(OFFICIAL_SERVER).toBe("https://tekboard.eu");
    expect(officialAvailable()).toBe(true);
    expect(hostingOf("https://TekBoard.eu/")).toBe("official");
    expect(officialAvailable("")).toBe(false);
    expect(officialAvailable("http://x.example")).toBe(false);
    expect(officialAvailable("https://tekboard.example")).toBe(true);
  });
  it("tells official from personal", () => {
    expect(hostingOf(null)).toBeNull();
    expect(hostingOf("https://a.example", "https://a.example/")).toBe("official");
    expect(hostingOf("https://b.example", "https://a.example")).toBe("own");
    expect(hostingOf("https://b.example", "")).toBe("own");
  });
});

describe("what Phone shows", () => {
  it("nothing without the cloud feature (or without its commands)", () => {
    expect(phoneView({ ...base, feature: false })).toBe("unavailable");
    expect(phoneView({ ...base, missing: true, status: undefined })).toBe("unavailable");
  });
  it("loads, then asks for a hosting on first launch", () => {
    expect(phoneView({ ...base, status: undefined })).toBe("loading");
    expect(phoneView(base)).toBe("hosting");
  });
  it("my own server goes through the guide, then the account", () => {
    expect(phoneView({ ...base, choice: "own" })).toBe("guide");
    expect(phoneView({ ...base, choice: "own", server: "https://tek.example" })).toBe("account");
    expect(phoneView({ ...base, choice: "official" })).toBe("account");
  });
  it("staying local is kept, and a choice wins over it", () => {
    expect(phoneView({ ...base, stayLocal: true })).toBe("local");
    expect(phoneView({ ...base, stayLocal: true, choice: "own" })).toBe("guide");
  });
  it("an account is the ready screen, whatever was chosen", () => {
    expect(phoneView({ ...base, status: status({ signedIn: true }), stayLocal: true, choice: "own" })).toBe("ready");
  });
  it("an account can go back to the choice, and stay local with TekConnect off", () => {
    const signed = { ...base, status: status({ signedIn: true }) };
    expect(phoneView({ ...signed, switching: true })).toBe("hosting");
    expect(phoneView({ ...signed, switching: true, choice: "own" })).toBe("guide");
    expect(phoneView({ ...signed, switching: true, choice: "own", server: "https://tek.example" })).toBe("account");
    expect(phoneView({ ...signed, stayLocal: true, disabled: true })).toBe("local");
    expect(phoneView({ ...signed, stayLocal: false, disabled: true })).toBe("ready");
  });
});

describe("pairing steps", () => {
  it("go from server to code, in order", () => {
    expect(PAIR_STEPS).toEqual(["server", "categories", "qr", "code"]);
    expect(pairStepNow({ stage: "categories", code: null })).toBe("categories");
    expect(pairStepNow({ stage: "pairing", code: null })).toBe("qr");
    expect(pairStepNow({ stage: "pairing", code: "123456" })).toBe("code");
  });
  it("marks the done, current and next steps", () => {
    expect(stepStates("qr").map((s) => s.state)).toEqual(["done", "done", "now", "next"]);
    expect(stepStates("categories")[0].state).toBe("done");
  });
  it("counts down to the expiry and never below zero", () => {
    expect(secondsLeft(1100, 1000)).toBe(100);
    expect(secondsLeft(900, 1000)).toBe(0);
    expect(clock(247)).toBe("4:07");
    expect(clock(-3)).toBe("0:00");
  });
});

describe("the connection test", () => {
  it("explains each failure with a way out", () => {
    for (const kind of ["dns", "refused", "timeout", "tls", "not_tekconnect", "http"] as const) {
      const d = diagnose(check({ kind, mobilePage: false, httpStatus: 502 }));
      expect(d.tone).toBe("danger");
      expect(d.fix).toBeTruthy();
    }
  });
  it("a reachable server without the phone's page is a warning, not a failure", () => {
    expect(diagnose(check({})).tone).toBe("ok");
    expect(diagnose(check({ mobilePage: false })).tone).toBe("warn");
  });
  it("lets the user go on only after a successful test", () => {
    expect(checkAllowsContinue(undefined)).toBe(false);
    expect(checkAllowsContinue(check({ kind: "tls" }))).toBe(false);
    expect(checkAllowsContinue(check({}))).toBe(true);
    expect(INSTALL_COMMAND).toContain("install.sh");
  });
});

describe("the privacy summary and the devices", () => {
  it("counts phones, not computers, and reads each category", () => {
    const s = privacySummary(status({ signedIn: true, server: "https://x.example" }), "https://x.example");
    expect(s).toMatchObject({ hosting: "official", agenda: true, projects: false, tasks: true, stats: false, presence: false, phones: 1, connected: true });
  });
  it("tells an ignored device, an active one and an idle one", () => {
    expect(deviceState("X", ["X"], 1000, 1100)).toBe("ignored");
    expect(deviceState("X", [], 1000, 1100)).toBe("active");
    expect(deviceState("X", [], 1000, 1000 + 3 * 86_400)).toBe("idle");
    expect(deviceState("X", [], null, 1000)).toBe("idle");
  });
});

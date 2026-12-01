import { describe, expect, it } from "vitest";
import { isIos, isIosBrowser, pairFragmentFromLink } from "./scan";

const b64u = (n: number, first?: number) => {
  const a = new Uint8Array(n).fill(7);
  if (first !== undefined) a[0] = first;
  return btoa(String.fromCharCode(...a)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};
const frag = `#${"a".repeat(32)}.${b64u(65, 4)}.${b64u(32)}`;
const O = "https://tekboard.eu";

describe("pairFragmentFromLink", () => {
  it("accepts a link of this origin, trimmed", () => {
    expect(pairFragmentFromLink(`  ${O}/m/pair${frag}\n`, O)).toBe(frag);
  });
  it("refuses another origin, host or scheme", () => {
    expect(pairFragmentFromLink(`https://evil.example/m/pair${frag}`, O)).toBeNull();
    expect(pairFragmentFromLink(`http://tekboard.eu/m/pair${frag}`, O)).toBeNull();
    expect(pairFragmentFromLink(`https://tekboard.eu.evil.example/m/pair${frag}`, O)).toBeNull();
  });
  it("refuses another path", () => {
    expect(pairFragmentFromLink(`${O}/m/${frag}`, O)).toBeNull();
    expect(pairFragmentFromLink(`${O}/m/pair/x${frag}`, O)).toBeNull();
    expect(pairFragmentFromLink(`${O}/pair${frag}`, O)).toBeNull();
  });
  it("refuses garbage and malformed payloads", () => {
    expect(pairFragmentFromLink("", O)).toBeNull();
    expect(pairFragmentFromLink("coucou", O)).toBeNull();
    expect(pairFragmentFromLink(frag, O)).toBeNull();
    expect(pairFragmentFromLink(`${O}/m/pair`, O)).toBeNull();
    expect(pairFragmentFromLink(`${O}/m/pair#abc.def.ghi`, O)).toBeNull();
  });
});

describe("iOS detection", () => {
  const iphone = { userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)" };
  const none = () => ({ matches: false });
  const standalone = () => ({ matches: true });
  it("recognises iPhone and iPadOS", () => {
    expect(isIos(iphone)).toBe(true);
    expect(isIos({ userAgent: "Macintosh", platform: "MacIntel", maxTouchPoints: 5 })).toBe(true);
    expect(isIos({ userAgent: "Macintosh", platform: "MacIntel", maxTouchPoints: 0 })).toBe(false);
    expect(isIos({ userAgent: "Android" })).toBe(false);
  });
  it("is a browser tab only when not standalone", () => {
    expect(isIosBrowser({ ...iphone, standalone: false }, none)).toBe(true);
    expect(isIosBrowser({ ...iphone, standalone: true }, none)).toBe(false);
    expect(isIosBrowser(iphone, none)).toBe(true);
    expect(isIosBrowser(iphone, standalone)).toBe(false);
  });
  it("never concerns other systems", () => {
    expect(isIosBrowser({ userAgent: "Android", standalone: false }, none)).toBe(false);
  });
});

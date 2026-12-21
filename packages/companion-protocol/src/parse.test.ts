// @vitest-environment node
import { describe, expect, it } from "vitest";
import handshakeInvalid from "../fixtures/handshake-invalid.json";
import handshakeValid from "../fixtures/handshake-valid.json";
import pcInvalid from "../fixtures/pc-invalid.json";
import pcValid from "../fixtures/pc-valid.json";
import phoneInvalid from "../fixtures/phone-invalid.json";
import phoneValid from "../fixtures/phone-valid.json";
import { encodePairingCode, parseHandshake, parsePairDetails, parsePairingCode, parsePcMessage, parsePhoneMessage } from "./parse";

// The same fixtures are parsed by src-tauri/src/companion/protocol.rs.
describe("companion protocol fixtures", () => {
  it.each(phoneValid.map((m) => [m.type, m] as const))("accepts phone message %s", (_, message) => {
    const parsed = parsePhoneMessage(message);
    expect(parsed).toEqual({ ok: true, value: message });
  });

  it.each(phoneInvalid.map((m, i) => [i, m] as const))("refuses phone message #%i", (_, message) => {
    expect(parsePhoneMessage(message).ok).toBe(false);
  });

  it.each(pcValid.map((m) => [m.id, m] as const))("accepts PC message %s", (_, message) => {
    expect(parsePcMessage(message)).toEqual({ ok: true, value: message });
  });

  it.each(pcInvalid.map((m, i) => [i, m] as const))("refuses PC message #%i", (_, message) => {
    expect(parsePcMessage(message).ok).toBe(false);
  });

  it.each(handshakeValid.map((m) => [m.type, m] as const))("accepts handshake %s", (_, message) => {
    expect(parseHandshake(message)).toEqual({ ok: true, value: message });
  });

  it.each(handshakeInvalid.map((m, i) => [i, m] as const))("refuses handshake #%i", (_, message) => {
    expect(parseHandshake(message).ok).toBe(false);
  });
});

describe("screenshots of several displays", () => {
  const shot = { mime: "image/png", width: 1, height: 1, data: "AA==" };
  const result = (more: unknown) => ({ type: "task.result", id: "r", ts: 1, taskId: "t-1", ok: true, text: "", screenshot: shot, error: null, moreScreenshots: more });

  it("takes up to three more displays and leaves an empty list out", () => {
    expect(parsePcMessage(result([shot, shot, shot]))).toMatchObject({ ok: true, value: { moreScreenshots: [shot, shot, shot] } });
    const none = parsePcMessage(result([]));
    expect(none.ok && "moreScreenshots" in none.value).toBe(false);
  });

  it("refuses more than three", () => {
    expect(parsePcMessage(result([shot, shot, shot, shot])).ok).toBe(false);
  });
});

describe("the PC's design (2.0)", () => {
  const design = { type: "design.config", id: "d", ts: 1, accent: "#8fb6ff", material: "glass", corners: 112, motion: "springy", backdrop: ["#3d5661", "#0d0f12"], glassTint: "#46525a", glassOpacity: 54 };
  const wrong = (change: object) => parsePcMessage({ ...design, ...change }).ok;

  it("takes only plain colours and numbers in range", () => {
    expect(parsePcMessage(design)).toEqual({ ok: true, value: design });
    for (const accent of ["red", "#FFF", "#8FB6FF", "url(x)", "#8fb6ff;", 7]) expect(wrong({ accent })).toBe(false);
    for (const backdrop of [["#000000"], ["#000000", "x"], Array(5).fill("#000000"), "#000000"]) expect(wrong({ backdrop })).toBe(false);
    for (const corners of [59, 151, 100.5, "100"]) expect(wrong({ corners })).toBe(false);
    for (const glassOpacity of [-1, 101, null]) expect(wrong({ glassOpacity })).toBe(false);
    expect(wrong({ glassTint: "blue" })).toBe(false);
  });

  it("carries nothing it doesn't know on to the app", () => {
    const parsed = parsePcMessage({ ...design, backdropImage: "C:\\Users\\me\\holiday.png" });
    expect(parsed).toEqual({ ok: true, value: design });
  });
});

describe("pairing", () => {
  const key = "A".repeat(43);

  it("round-trips the QR code", () => {
    const code = { pcId: "pc-1", pcPub: key, secret: key, hosts: ["192.168.1.20:47621", "[fe80::1]:47621"], expiresAt: 1762600120000 };
    expect(parsePairingCode(encodePairingCode(code))).toEqual({ ok: true, value: code });
  });

  it("refuses other QR codes", () => {
    expect(parsePairingCode("https://example.com").ok).toBe(false);
    expect(parsePairingCode(`nova-companion:1?pc=pc-1&pk=${key}&s=short&h=1.2.3.4:1&exp=1`).ok).toBe(false);
    expect(parsePairingCode(`nova-companion:1?pc=pc-1&pk=${key}&s=${key}&h=evil host:1&exp=1`).ok).toBe(false);
  });

  it("checks the pairing details", () => {
    expect(parsePairDetails({ deviceName: " Pixel 9 ", platform: "android", devicePub: key, approvalKey: key })).toEqual({
      ok: true,
      value: { deviceName: "Pixel 9", platform: "android", devicePub: key, approvalKey: key },
    });
    expect(parsePairDetails({ deviceName: "  ", platform: "android", devicePub: key, approvalKey: key }).ok).toBe(false);
    expect(parsePairDetails({ deviceName: "x", platform: "windows", devicePub: key, approvalKey: key }).ok).toBe(false);
  });
});

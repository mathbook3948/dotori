import { expect, test } from "bun:test";
import { CARRIED_MOST } from "../link/link";
import { isImage, kindOf, namedAs, pastCarrying, sizeOf } from "./names";
import { encoded } from "./base64";

test("bytes read as standard base64, whatever their count", () => {
  expect(encoded(new TextEncoder().encode("hi"))).toBe("aGk=");
  for (const length of [0, 1, 2, 3, 4, 5, 6, 255, 0x10001]) {
    const bytes = Uint8Array.from({ length }, (_, n) => (n * 37 + 11) % 256);
    expect(encoded(bytes)).toBe(Buffer.from(bytes).toString("base64"));
  }
});

test("a file's size is counted from its base64", () => {
  expect(sizeOf("aGk=")).toBe(2);
  expect(sizeOf("aGVsbG8=")).toBe(5);
  expect(sizeOf("aGVsbG8h")).toBe(6);
});

test("a photo is named for the bytes it carries", () => {
  expect(namedAs("IMG_0001.HEIC", "file:///cache/ABC.jpg")).toBe(
    "IMG_0001.jpg",
  );
  expect(namedAs("beach.png", "file:///cache/x.PNG")).toBe("beach.png");
  expect(namedAs(null, "file:///cache/x.jpeg")).toBe("photo.jpeg");
  expect(namedAs("scan", "blob:http://localhost/1234")).toBe("scan");
});

test("a file's kind is its extension, as the PC window shows it", () => {
  expect(kindOf("plan.pdf")).toBe("PDF");
  expect(kindOf("notes")).toBe("");
});

test("pictures are told apart by their names", () => {
  expect(isImage("a.JPG") && isImage("b.webp")).toBe(true);
  expect(isImage("report.pdf")).toBe(false);
});

test("a file known to be past what a message carries is not read", () => {
  expect(pastCarrying(CARRIED_MOST + 1)).toBe(true);
  expect(pastCarrying(CARRIED_MOST)).toBe(false);
  expect(pastCarrying(undefined)).toBe(false);
  expect(pastCarrying(null)).toBe(false);
});

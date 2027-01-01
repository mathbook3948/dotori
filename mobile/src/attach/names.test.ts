import { expect, test } from "bun:test";
import { CARRIED_MOST } from "../link/link";
import { isImage, kindOf, namedAs, pastCarrying, sizeOf } from "./names";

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

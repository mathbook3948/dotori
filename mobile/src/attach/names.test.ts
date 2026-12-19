import { expect, test } from "bun:test";
import { isImage, kindOf, namedAs, sizeOf } from "./names";
import { encoded } from "./read";

test("bytes read as standard base64, in chunks too", () => {
  expect(encoded(new TextEncoder().encode("hi"))).toBe("aGk=");
  const many = new Uint8Array(0x8000 * 2 + 5).fill(65);
  expect(atob(encoded(many))).toBe("A".repeat(many.length));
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

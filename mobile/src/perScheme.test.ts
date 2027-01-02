import { expect, test } from "bun:test";
import { perScheme } from "./perScheme";

test("the styles of every screen in a scheme are made once, as soon as one of them is used", () => {
  const made: string[] = [];
  const sheetsOf = (screen: string) =>
    perScheme((scheme) => {
      made.push(`${screen} ${scheme}`);
      return screen;
    });
  const chat = sheetsOf("chat");
  const page = sheetsOf("page");
  expect(made).toEqual([]);
  expect(chat.dark).toBe("chat");
  expect(made).toEqual(["chat dark", "page dark"]);
  expect(page.dark).toBe("page");
  expect(made).toEqual(["chat dark", "page dark"]);
});

import { describe, expect, test } from "bun:test";
import { compile } from "./compiler";
import { fileURLToPath } from "node:url";

const file = fileURLToPath(new URL("../src/Probe.tsx", import.meta.url));

describe("the React Compiler refuses code that breaks the rules of React", () => {
  test.each([
    [
      "a hook called under a condition",
      `import { useState } from "react";
       export function Probe({ on }: { on: boolean }) {
         if (on) { useState(0); }
         return null;
       }`,
    ],
    [
      "a hook called after an early return",
      `import { useState } from "react";
       export function Probe({ on }: { on: boolean }) {
         if (on) { return null; }
         const [count] = useState(0);
         return count;
       }`,
    ],
    [
      "state set while rendering",
      `import { useState } from "react";
       export function Probe() {
         const [count, setCount] = useState(0);
         setCount(count + 1);
         return count;
       }`,
    ],
    [
      "a ref read while rendering",
      `import { useRef } from "react";
       export function Probe() {
         const seen = useRef(0);
         return seen.current;
       }`,
    ],
    [
      "props changed while rendering",
      `export function Probe(props: { list: number[] }) {
         props.list = [];
         return <>{props.list.length}</>;
       }`,
    ],
    [
      "a value from a hook changed after it was rendered",
      `import { useState } from "react";
       export function Probe() {
         const [items] = useState<number[]>([]);
         function add() { items[0] = 1; }
         return <button onClick={add}>{items.length}</button>;
       }`,
    ],
  ])("%s", async (_, source) => {
    const refused = await compile(source, file).then(
      () => null,
      (error: unknown) => error,
    );
    expect(refused).toBeInstanceOf(Error);
  });
});

test("the compiler accepts a component that follows the rules", async () => {
  expect(
    await compile(
      `import { useState } from "react";
       export function Probe({ start }: { start: number }) {
         const [count, setCount] = useState(start);
         const doubled = count * 2;
         return [doubled, () => setCount(count + 1)];
       }`,
      file,
    ),
  ).toBeUndefined();
});

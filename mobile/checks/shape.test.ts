import { expect, test } from "bun:test";
import { MAX_LINES, shapeProblems } from "./shape";

test("a small, simple component passes", () => {
  const source = `
    export function Badge({ label }: { readonly label: string | null }) {
      return label === null ? null : <Text>{label}</Text>;
    }
  `;
  expect(shapeProblems(source, "src/Badge.tsx")).toEqual([]);
});

test("a giant component past the line limit is refused", () => {
  const filler = Array.from({ length: MAX_LINES }, () => "  const x = 1;").join(
    "\n",
  );
  const source = `export function Huge() {\n${filler}\n  return null;\n}\n`;
  const problems = shapeProblems(source, "src/Huge.tsx");
  expect(problems).toHaveLength(1);
  expect(problems[0]).toContain("Huge is");
});

test("a component with excessive branching is refused", () => {
  const branches = Array.from(
    { length: 17 },
    (_, i) => `  if (n === ${String(i)}) { return null; }`,
  ).join("\n");
  const source = `export function Tangled({ n }: { readonly n: number }) {\n${branches}\n  return null;\n}\n`;
  const problems = shapeProblems(source, "src/Tangled.tsx");
  expect(problems).toHaveLength(1);
  expect(problems[0]).toContain("cyclomatic");
});

test("a plain non-component helper is not measured as a React function", () => {
  const branches = Array.from(
    { length: 17 },
    (_, i) => `  if (n === ${String(i)}) { return ${String(i)}; }`,
  ).join("\n");
  const source = `export function parseCode(n: number) {\n${branches}\n  return 0;\n}\n`;
  expect(shapeProblems(source, "src/parse.ts")).toEqual([]);
});

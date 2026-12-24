import { Glob } from "bun";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const root = fileURLToPath(new URL("..", import.meta.url));

export const MAX_LINES = 300;
export const MAX_CYCLOMATIC = 16;
export const MAX_COGNITIVE = 16;

const REACT_NAME = /^([A-Z]|use[A-Z])/;

type Scores = {
  cyclomatic: number;
  cognitive: number;
};

function isLogicalOperator(kind: ts.SyntaxKind): boolean {
  return (
    kind === ts.SyntaxKind.AmpersandAmpersandToken ||
    kind === ts.SyntaxKind.BarBarToken ||
    kind === ts.SyntaxKind.QuestionQuestionToken
  );
}

function measureFunction(node: ts.FunctionDeclaration): Scores {
  const scores: Scores = { cyclomatic: 1, cognitive: 0 };

  function walk(current: ts.Node, depth: number, inElseIf: boolean): void {
    if (ts.isIfStatement(current)) {
      scores.cyclomatic += 1;
      scores.cognitive += inElseIf ? 1 : 1 + depth;
      walk(current.expression, depth, false);
      walk(current.thenStatement, depth + 1, false);
      if (current.elseStatement !== undefined) {
        if (ts.isIfStatement(current.elseStatement)) {
          walk(current.elseStatement, depth, true);
        } else {
          scores.cognitive += 1;
          walk(current.elseStatement, depth + 1, false);
        }
      }
      return;
    }

    if (
      ts.isForStatement(current) ||
      ts.isForInStatement(current) ||
      ts.isForOfStatement(current) ||
      ts.isWhileStatement(current) ||
      ts.isDoStatement(current) ||
      ts.isCatchClause(current)
    ) {
      scores.cyclomatic += 1;
      scores.cognitive += 1 + depth;
      ts.forEachChild(current, (child) => walk(child, depth + 1, false));
      return;
    }

    if (ts.isSwitchStatement(current)) {
      scores.cognitive += 1 + depth;
      walk(current.expression, depth, false);
      for (const clause of current.caseBlock.clauses) {
        if (ts.isCaseClause(clause)) {
          scores.cyclomatic += 1;
        }
        ts.forEachChild(clause, (child) => walk(child, depth + 1, false));
      }
      return;
    }

    if (ts.isConditionalExpression(current)) {
      scores.cyclomatic += 1;
      scores.cognitive += 1 + depth;
      walk(current.condition, depth, false);
      walk(current.whenTrue, depth + 1, false);
      walk(current.whenFalse, depth + 1, false);
      return;
    }

    if (
      ts.isBinaryExpression(current) &&
      isLogicalOperator(current.operatorToken.kind)
    ) {
      scores.cyclomatic += 1;
      const parentSame =
        ts.isBinaryExpression(current.parent) &&
        current.parent.operatorToken.kind === current.operatorToken.kind;
      if (!parentSame) {
        scores.cognitive += 1;
      }
      ts.forEachChild(current, (child) => walk(child, depth, false));
      return;
    }

    if (
      current !== node &&
      (ts.isFunctionDeclaration(current) ||
        ts.isFunctionExpression(current) ||
        ts.isArrowFunction(current) ||
        ts.isMethodDeclaration(current))
    ) {
      ts.forEachChild(current, (child) => walk(child, depth + 1, false));
      return;
    }

    ts.forEachChild(current, (child) => walk(child, depth, false));
  }

  if (node.body !== undefined) {
    walk(node.body, 0, false);
  }
  return scores;
}

export function shapeProblems(source: string, filename: string): string[] {
  const kind = filename.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const file = ts.createSourceFile(
    filename,
    source,
    ts.ScriptTarget.Latest,
    true,
    kind,
  );
  const problems: string[] = [];

  for (const statement of file.statements) {
    if (
      !ts.isFunctionDeclaration(statement) ||
      statement.name === undefined ||
      statement.body === undefined
    ) {
      continue;
    }
    const name = statement.name.text;
    if (!REACT_NAME.test(name)) {
      continue;
    }
    const start = file.getLineAndCharacterOfPosition(
      statement.getStart(file),
    ).line;
    const end = file.getLineAndCharacterOfPosition(statement.getEnd()).line;
    const lines = end - start + 1;
    if (lines > MAX_LINES) {
      problems.push(
        `${filename}:${String(start + 1)} ${name} is ${String(lines)} lines (limit ${String(MAX_LINES)}): split it into smaller components or pure helpers`,
      );
    }
    const scores = measureFunction(statement);
    if (
      scores.cyclomatic > MAX_CYCLOMATIC ||
      scores.cognitive > MAX_COGNITIVE
    ) {
      problems.push(
        `${filename}:${String(start + 1)} ${name} has cyclomatic ${String(scores.cyclomatic)} (limit ${String(MAX_CYCLOMATIC)}) and cognitive ${String(scores.cognitive)} (limit ${String(MAX_COGNITIVE)}): extract branches into focused components or helpers`,
      );
    }
  }

  return problems;
}

async function allProblems(): Promise<string[]> {
  const found: string[] = [];
  for await (const path of new Glob("{app,src}/**/*.{ts,tsx}").scan(root)) {
    if (path.includes(".test.")) {
      continue;
    }
    const source = await Bun.file(`${root}${path}`).text();
    for (const problem of shapeProblems(source, path)) {
      found.push(problem);
    }
  }
  return found;
}

if (import.meta.main) {
  const found = await allProblems();
  for (const problem of found) {
    process.stderr.write(`${problem}\n`);
  }
  process.exit(found.length === 0 ? 0 : 1);
}

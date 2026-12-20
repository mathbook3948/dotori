import type { Block, Run, Word } from "./link";

function run(text: string, bold = false, code = false): Run {
  return { text, bold, code };
}

function plain(text: string): Word[] {
  return text.split(" ").map((word) => [run(word)]);
}

function bold(text: string): Word[] {
  return text.split(" ").map((word) => [run(word, true)]);
}

export const SAMPLE_ASK = "샘플";
export const SAMPLE_THINK = "생각 샘플";

export const SAMPLE_TEXT = [
  "## 내일 할 일",
  "",
  "- **오전 10시** 치과 예약",
  "- 장보기: `우유`, 달걀",
  "  - 달걀은 한 판",
  "1. 보고서 마무리",
  "",
  "| 할 일 | 걸리는 시간 |",
  "|:--|--:|",
  "| 산책 | 30분 |",
  "| 책 읽기 | 1시간 |",
  "",
  "```",
  "알람 7:00",
  "```",
].join("\n");

export const SAMPLE_BLOCKS: readonly Block[] = [
  { kind: "heading", words: plain("내일 할 일") },
  { kind: "gap" },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: [...bold("오전 10시"), ...plain("치과 예약")],
  },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: [
      [run("장보기:")],
      [run("우유", false, true), run(",")],
      [run("달걀")],
    ],
  },
  { kind: "item", depth: 1, mark: "•", words: plain("달걀은 한 판") },
  { kind: "item", depth: 0, mark: "1.", words: plain("보고서 마무리") },
  { kind: "gap" },
  {
    kind: "table",
    columns: ["start", "end"],
    head: [plain("할 일"), plain("걸리는 시간")],
    rows: [
      [plain("산책"), plain("30분")],
      [plain("책 읽기"), plain("1시간")],
    ],
  },
  { kind: "gap" },
  { kind: "code", lines: ["알람 7:00"] },
];

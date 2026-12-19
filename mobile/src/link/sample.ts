import type { Ask, Block, Run, Word } from "./link";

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

export const SAMPLE_CARD_ASK = "허락 샘플";

export const SAMPLE_CARD: Ask = {
  id: 1,
  title: "도토리가 이 일을 해도 될지 물어요",
  rows: [
    { id: "0:도구", label: "도구", value: "gmail send_email" },
    {
      id: "1:하는 일",
      label: "하는 일",
      value: "민아에게 내일 약속 시간을 알려요",
    },
    { id: "2:받는 사람", label: "받는 사람", value: "mina@example.com" },
    { id: "3:내용", label: "내용", value: "내일 오후 3시에 역 앞에서 만나요." },
  ],
  cut: false,
  answerable: true,
};

export const SAMPLE_SENT = "민아에게 메일을 보냈어요.";

export const SAMPLE_FAILURE_ASK = "실패 샘플";

export const SAMPLE_FAILURE_DETAIL =
  '529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}';

export const SAMPLE_RETRIED = "다시 해 봤어요. 이번엔 답할 수 있어요.";

export const SAMPLE_GOT = "받았어요. 살펴볼게요.";

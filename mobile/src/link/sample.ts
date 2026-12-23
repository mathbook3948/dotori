import type {
  FillCard,
  LogInCard,
  PageAsk,
  Picture,
  SiteLogin,
} from "../browser/screen";
import type {
  Room,
  Ask,
  Block,
  Came,
  FactPage,
  Figure,
  FormAsk,
  Hinted,
  MemoryList,
  RoutineList,
  Run,
  SkillList,
  SkillPage,
  UsageReport,
  Word,
  SettingsPage,
  SettingsPart,
  SettingsRow,
} from "./link";
import { encoded } from "../attach/base64";
import { FIRST } from "../character.gen";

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
export const SAMPLE_PERSONA_ASK = "캐릭터 샘플";
export const SAMPLE_PC_PERSONA = {
  name: "도토리",
  language: "ko",
  ...FIRST,
} as const;
export const SAMPLE_PERSONA = {
  name: "밤톨",
  language: "ko",
  kind: "chestnut",
  texture: "speckle",
  body: "chestnut",
  top: "bark",
} as const;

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
    { id: "0:도구", label: "도구", value: "gmail send_email", code: false },
    {
      id: "1:하는 일",
      label: "하는 일",
      value: "민아에게 내일 약속 시간을 알려요",
      code: false,
    },
    {
      id: "2:받는 사람",
      label: "받는 사람",
      value: "mina@example.com",
      code: false,
    },
    {
      id: "3:내용",
      label: "내용",
      value: "내일 오후 3시에 역 앞에서 만나요.",
      code: false,
    },
  ],
  cut: false,
  answerable: true,
};

export const SAMPLE_SENT = "민아에게 메일을 보냈어요.";

export const SAMPLE_SHELL_ASK = "명령 샘플";

export const SAMPLE_SHELL: Ask = {
  id: 2,
  title: "도토리가 이 일을 해도 될지 물어요",
  rows: [
    {
      id: "0:하는 일",
      label: "하는 일",
      value: "디스크 남은 공간을 봐요",
      code: false,
    },
    { id: "1:명령", label: "명령", value: "df -h /", code: true },
  ],
  cut: false,
  answerable: true,
};

export const SAMPLE_SHELL_CAME: Came = {
  note: null,
  body: [],
  outputs: [
    {
      id: "0:결과",
      label: "결과",
      text: "Filesystem      Size  Used Avail Use% Mounted on\n/dev/nvme0n1p2  468G  201G  244G  46% /",
    },
  ],
};

export const SAMPLE_SHELL_SAID = "디스크는 244GB 남았어요.";

export const SAMPLE_FAILURE_ASK = "실패 샘플";

export const SAMPLE_FAILURE_DETAIL =
  '529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}';

export const SAMPLE_RETRIED = "다시 해 봤어요. 이번엔 답할 수 있어요.";

export const SAMPLE_GOT = "받았어요. 살펴볼게요.";

export const SAMPLE_FORM_ASK = "토큰 맡길게";

export const SAMPLE_FORM: FormAsk = {
  id: 2,
  title: "todoist 토큰을 맡겨 주세요",
  lines: ["api.todoist.com에 보낼 때만 써요"],
  fields: [{ id: "value", label: "토큰이나 키", hidden: true }],
  keep: "맡기기",
  later: "나중에",
  onPc: false,
};

export const SAMPLE_FORM_KEPT = "todoist 토큰을 금고에 맡겼어요";

export const SAMPLE_FORM_LATER = "나중에 하기로 했어요";

export const SAMPLE_TRAFFIC_ASK = "채널 샘플";

export const SAMPLE_ROOM_NAME = "#점심";

export const SAMPLE_ROOM: Room = {
  kind: "shared",
  group: null,
  name: SAMPLE_ROOM_NAME,
  thread: null,
};

export const SAMPLE_TRAFFIC_ASKED = "오늘 점심 뭐 먹을까?";

export const SAMPLE_TRAFFIC_TOLD =
  "회사 앞 국숫집 어때요? 12시 전에 가면 안 기다려요.";

export const SAMPLE_ROUTINE = "아침 브리핑";

export const SAMPLE_ROUTINE_TOLD =
  "오늘은 맑고 낮 최고 9도예요. 오후 3시에 민아와 약속이 있어요.";

export const SAMPLE_FILL_ASK = "로그인 샘플";

export const SAMPLE_FILL: FillCard = {
  kind: "fill",
  id: 11,
  title: "쇼핑몰 로그인",
  hint: null,
  host: "shop.example.com",
  fields: [
    { id: "3", label: "아이디", secret: false },
    { id: "4", label: "비밀번호", secret: true },
  ],
  checks: [{ id: "5", label: "로그인 상태 유지", on: false }],
  submit: { id: "6", label: "로그인" },
  links: [{ id: "7", label: "비밀번호 찾기" }],
  keep: { on: true, id: null },
};

export const SAMPLE_FILLED = "로그인했어요. 장바구니를 볼게요.";

export const SAMPLE_KEPT_ASK = "계정 샘플";

export const SAMPLE_KEPT: LogInCard = {
  kind: "logIn",
  id: 12,
  site: "쇼핑몰",
  accounts: [
    { id: "0", name: "mina" },
    { id: "1", name: "mina.work" },
  ],
  host: "shop.example.com",
  path: "/login",
};

export const SAMPLE_SITE_LOGIN_ASK = "사이트 로그인 샘플";

export const SAMPLE_SITE_LOGIN: SiteLogin = {
  id: 13,
  site: "https://intranet.example.com",
  again: false,
};

export const SAMPLE_PAGE_ASK = "브라우저 샘플";

export const SAMPLE_PAGE_URL = "https://shop.example.com/check";

export const SAMPLE_PAGE: PageAsk = {
  id: 14,
  text: "로봇이 아니라는 확인을 눌러 주세요.",
};

export const SAMPLE_BROWSER_DONE = "고마워요. 이어서 할게요.";

const PAGE_SVG = [
  '<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800" viewBox="0 0 1280 800">',
  '<rect width="1280" height="800" fill="#f6f7f9"/>',
  '<rect width="1280" height="72" fill="#1f2a44"/>',
  '<text x="48" y="46" font-family="sans-serif" font-size="26" font-weight="700" fill="#ffffff">SHOP</text>',
  '<rect x="390" y="170" width="500" height="380" rx="16" fill="#ffffff" stroke="#e3e6eb"/>',
  '<text x="440" y="240" font-family="sans-serif" font-size="30" font-weight="700" fill="#1f2a44">Security check</text>',
  '<text x="440" y="285" font-family="sans-serif" font-size="20" fill="#5b6476">Confirm that you are a person.</text>',
  '<rect x="440" y="330" width="400" height="96" rx="8" fill="#f9fafb" stroke="#d5d9e0"/>',
  '<rect x="468" y="360" width="36" height="36" rx="6" fill="#ffffff" stroke="#9aa3b2" stroke-width="2"/>',
  '<text x="524" y="386" font-family="sans-serif" font-size="22" fill="#1f2a44">I am not a robot</text>',
  '<rect x="440" y="460" width="400" height="52" rx="10" fill="#2f6fed"/>',
  '<text x="640" y="494" text-anchor="middle" font-family="sans-serif" font-size="20" font-weight="700" fill="#ffffff">Continue</text>',
  "</svg>",
].join("");

export const SAMPLE_PICTURE: Picture = {
  uri: `data:image/svg+xml;base64,${encoded(Uint8Array.from(PAGE_SVG, (letter) => letter.charCodeAt(0)))}`,
  width: 1280,
  height: 800,
};

export const SAMPLE_CITIES = ["서울", "부산", "제주"] as const;

export type SamplePage = {
  readonly checked: boolean;
  readonly typing: boolean;
  readonly name: string;
  readonly city: number;
  readonly sent: boolean;
};

export const SAMPLE_PAGE_START: SamplePage = {
  checked: false,
  typing: false,
  name: "",
  city: 0,
  sent: false,
};

export const SAMPLE_CONFIRM = "Send it now?";

export type SampleSpot = "check" | "name" | "city" | "go" | "elsewhere";

const SPOTS: readonly (readonly [SampleSpot, number, number])[] = [
  ["check", 140, 196],
  ["name", 224, 268],
  ["city", 300, 344],
  ["go", 376, 424],
];

export function sampleSpot(y: number): SampleSpot {
  const found = SPOTS.find(([, top, bottom]) => y >= top && y <= bottom);
  return found === undefined ? "elsewhere" : found[0];
}

function escaped(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

const PHONE_PAGE_LOOK = [
  "<style>",
  "text{font-family:sans-serif;fill:#1f2a44}",
  ".ground{fill:#f6f7f9}.bar{fill:#1f2a44}.brand{fill:#ffffff;font-weight:700}",
  ".card{fill:#ffffff;stroke:#d5d9e0}.label{fill:#5b6476}",
  ".box{fill:#ffffff;stroke:#9aa3b2;stroke-width:2}.ticked{fill:#2f6fed;stroke:#2f6fed;stroke-width:2}",
  ".tick{fill:none;stroke:#ffffff;stroke-width:3}",
  ".focused{fill:#ffffff;stroke:#2f6fed;stroke-width:2}",
  ".go{fill:#2f6fed}.goText{fill:#ffffff;font-weight:700}",
  "</style>",
].join("");

export const SAMPLE_HELD = { width: 1280, height: 800, left: 400 } as const;

export function sampleHeldPage(page: SamplePage): Picture {
  const { width, height, left } = SAMPLE_HELD;
  const wide = width - left * 2;
  const field = (top: number, label: string, value: string, on: boolean) =>
    [
      `<text x="${left}" y="${top - 8}" font-size="13" class="label">${label}</text>`,
      `<rect x="${left}" y="${top}" width="${wide}" height="44" rx="8" class="${on ? "focused" : "card"}"/>`,
      `<text x="${left + 12}" y="${top + 28}" font-size="16">${escaped(value)}</text>`,
    ].join("");
  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">`,
    PHONE_PAGE_LOOK,
    `<rect width="${width}" height="${height}" class="ground"/>`,
    `<rect width="${width}" height="56" class="bar"/>`,
    '<text x="24" y="36" font-size="20" class="brand">SHOP</text>',
    `<text x="${left}" y="104" font-size="22" font-weight="700">Security check</text>`,
    `<rect x="${left}" y="140" width="${wide}" height="56" rx="8" class="card"/>`,
    `<rect x="${left + 16}" y="154" width="28" height="28" rx="6" class="${page.checked ? "ticked" : "box"}"/>`,
    page.checked
      ? `<path d="M${left + 23} 168 l6 6 l11 -12" class="tick"/>`
      : "",
    `<text x="${left + 56}" y="174" font-size="16">I am not a robot</text>`,
    field(224, "Name", page.name, page.typing),
    field(300, "City", SAMPLE_CITIES[page.city] ?? "", false),
    `<rect x="${left}" y="376" width="${wide}" height="48" rx="10" class="go"/>`,
    `<text x="${width / 2}" y="406" text-anchor="middle" font-size="17" class="goText">Continue</text>`,
    page.sent
      ? `<text x="${left}" y="460" font-size="16" class="label">Sent</text>`
      : "",
    "</svg>",
  ].join("");
  return {
    uri: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`,
    width,
    height,
  };
}

export const SAMPLE_ROUTINES: RoutineList = {
  routines: [
    {
      id: "아침-브리핑",
      name: "아침 브리핑",
      about: "오늘 일정과 날씨를 정리해 알려 줘요",
      under: "매일 오전 8:00, Telegram에도 보내요",
      next: "내일 오전 8:00",
      on: true,
      failed: null,
      app: "telegram",
    },
    {
      id: "주간-정리",
      name: "주간 정리",
      about: "이번 주에 한 일과 다음 주 할 일을 정리해요",
      under: "일 오후 9:00, Slack에도 보내요",
      next: null,
      on: false,
      failed: null,
      app: "slack",
    },
    {
      id: "화분-물-주기-알림",
      name: "화분 물 주기 알림",
      about: "",
      under: "매일 오후 7:30",
      next: "내일 오후 7:30",
      on: true,
      failed: "마지막 실행이 실패했어요. 채팅창에서 이유를 물어보세요.",
      app: null,
    },
  ],
  broken: [],
  empty: {
    id: "empty",
    title: "아직 루틴이 없어요",
    hint: '채팅창에서 "평일 아침 8시에 오늘 일정 알려 줘"처럼 부탁해 보세요',
  },
  failed: null,
};

export const SAMPLE_SKILLS: SkillList = {
  skills: [
    {
      id: "shop-receipts",
      name: "shop-receipts",
      summary: "쇼핑몰 주문 내역에서 영수증을 받아 월별 폴더에 정리해요.",
      files: 2,
      site: "shop.example.com",
    },
    {
      id: "weekly-schedule",
      name: "weekly-schedule",
      summary: "다음 주 일정을 모아 월요일 아침에 짧게 알려 줘요.",
      files: 1,
      site: null,
    },
  ],
  broken: [],
  empty: {
    id: "empty",
    title: "아직 스킬이 없어요",
    hint: '채팅창에서 "경비 보고서 올리는 법을 스킬로 만들어 줘"처럼 부탁해 보세요',
  },
  failed: null,
};

const SAMPLE_SKILL_TEXT =
  "## 순서\n\n1. 주문 내역에서 이번 달 주문을 열어요.\n2. 주문마다 영수증을 PDF로 받아요.\n3. `영수증/2026-12` 폴더에 날짜 순으로 넣어요.\n\n받지 못한 영수증은 주문 번호와 함께 알려 줘요.";

export const SAMPLE_SKILL: SkillPage = {
  name: "shop-receipts",
  description:
    "쇼핑몰 주문 내역에서 영수증을 받아 월별 폴더에 정리해요. 주문 번호로 빠진 영수증을 찾아요.",
  site: "shop.example.com",
  body: [
    { kind: "heading", words: plain("순서") },
    { kind: "gap" },
    {
      kind: "item",
      depth: 0,
      mark: "1.",
      words: plain("주문 내역에서 이번 달 주문을 열어요."),
    },
    {
      kind: "item",
      depth: 0,
      mark: "2.",
      words: plain("주문마다 영수증을 PDF로 받아요."),
    },
    {
      kind: "item",
      depth: 0,
      mark: "3.",
      words: [
        [run("영수증/2026-12", false, true)],
        ...plain("폴더에 날짜 순으로 넣어요."),
      ],
    },
    { kind: "gap" },
    {
      kind: "line",
      words: plain("받지 못한 영수증은 주문 번호와 함께 알려 줘요."),
    },
  ],
  text: SAMPLE_SKILL_TEXT,
  base: "sample-base",
  files: [
    {
      id: "0:references/folders.md",
      path: "references/folders.md",
      text: "영수증/연-월/날짜_가게.pdf",
      last: true,
    },
  ],
};

export const SAMPLE_MEMORY: MemoryList = {
  query: "",
  overview: "기록 9개에서 기억 6개를 간직하고 있어요",
  facts: [
    {
      id: "f5",
      text: "민아는 따뜻한 보리차를 좋아한다",
      learned: "2026-12-19",
    },
    {
      id: "f4",
      text: "치과 예약은 금요일 오전 10시 30분",
      learned: "2026-12-19",
    },
    { id: "f3", text: "회사는 판교로 옮겼다", learned: "2026-12-19" },
    { id: "f0", text: "회사는 역삼에 있다", learned: "2026-12-19" },
    {
      id: "f2",
      text: "주말마다 한강에서 자전거를 탄다",
      learned: "2026-12-19",
    },
    { id: "f1", text: "고양이 이름은 호두", learned: "2026-12-19" },
  ],
  empty: { id: "empty", title: "아직 기억이 없어요", hint: "" },
  failed: null,
};

export const SAMPLE_NO_MATCH: Hinted = {
  id: "empty",
  title: "찾는 기억이 없어요",
  hint: "",
};

export const SAMPLE_FACTS: ReadonlyMap<string, FactPage> = new Map([
  [
    "f3",
    {
      id: "f3",
      text: "회사는 판교로 옮겼다",
      learned: "2026-12-19",
      heard: [
        {
          id: "r3",
          text: "다음 달부터 판교 사무실로 출근해",
          channel: "telegram",
          at: "2025-12-10 00:12",
        },
        {
          id: "r4",
          text: "판교로 옮기고 나서 출근이 30분 줄었어",
          channel: null,
          at: "2025-12-18 12:40",
        },
      ],
      around: [
        {
          id: "0:f0",
          label: "옛 기억",
          text: "회사는 역삼에 있다",
          when: "2025-03-02 ~ 2025-12-10",
          opens: "f0",
          undo: null,
        },
        {
          id: "1:f6",
          label: "합친 기억",
          text: "판교 사무실로 출근한다",
          when: "2025-12-18",
          opens: null,
          undo: { fact: "f6", label: "나누기" },
        },
      ],
    },
  ],
  [
    "f0",
    {
      id: "f0",
      text: "회사는 역삼에 있다",
      learned: "2026-12-19",
      heard: [
        {
          id: "r0",
          text: "역삼역 앞 회사까지 걸어서 10분이야",
          channel: null,
          at: "2025-12-09 23:30",
        },
      ],
      around: [
        {
          id: "0:f3",
          label: "새 기억",
          text: "회사는 판교로 옮겼다",
          when: "2025-12-10",
          opens: "f3",
          undo: null,
        },
      ],
    },
  ],
]);

const SAMPLE_SPANS: UsageReport["spans"] = [
  { id: "today", span: "today", label: "오늘" },
  { id: "week", span: "week", label: "7일" },
  { id: "month", span: "month", label: "30일" },
  { id: "all", span: "all", label: "전체" },
];

const LABELS = ["입력", "캐시 읽기", "캐시 쓰기", "출력"];

function figures(values: readonly string[]): readonly Figure[] {
  return values.map((value, n) => ({
    id: String(n),
    label: LABELS[n] ?? "",
    value,
  }));
}

const WEEK_HEIGHTS = [420, 180, 0, 760, 1000, 530, 610];
const WEEK_COUNTS = [
  "23,520",
  "10,080",
  "0",
  "42,560",
  "56,000",
  "29,680",
  "34,160",
];

export const SAMPLE_USAGE: UsageReport = {
  span: "week",
  spans: SAMPLE_SPANS,
  empty: null,
  total: "3억 4,017만 토큰",
  totals: figures(["2,904,183", "312,640,027", "24,113,580", "512,846"]),
  bars: WEEK_HEIGHTS.map((height, n) => ({
    id: String(n),
    name: `12월 ${String(13 + n)}일`,
    count: WEEK_COUNTS[n] ?? "0",
    height,
  })),
  models: {
    title: "모델별",
    rows: [
      {
        id: "0:claude-sonnet-5-5",
        first: true,
        name: "claude-sonnet-5-5",
        figures: figures(["1,204", "301,775,912", "24,087,301", "306,118"]),
        total: "3억 2,617만 토큰",
      },
      {
        id: "1:claude-haiku-5-5",
        first: false,
        name: "claude-haiku-5-5",
        figures: figures(["2,902,979", "10,864,115", "26,279", "206,728"]),
        total: "1,400만 토큰",
      },
    ],
  },
  works: {
    title: "용도별",
    rows: [
      {
        id: "0:대화",
        first: true,
        name: "대화",
        figures: figures(["980", "298,402,566", "23,990,417", "241,935"]),
        total: "3억 2,263만 토큰",
      },
      {
        id: "1:대화 요약",
        first: false,
        name: "대화 요약",
        figures: figures(["1,630,442", "14,237,461", "123,163", "150,377"]),
        total: "1,614만 토큰",
      },
      {
        id: "2:백그라운드 작업",
        first: false,
        name: "백그라운드 작업",
        figures: figures(["1,272,761", "0", "0", "120,534"]),
        total: "139만 토큰",
      },
    ],
  },
};

export const SAMPLE_NO_USAGE: UsageReport = {
  span: "today",
  spans: SAMPLE_SPANS,
  empty: "아직 쓴 토큰이 없어요",
  total: "",
  totals: [],
  bars: [],
  models: { title: "", rows: [] },
  works: { title: "", rows: [] },
};

export type KeptSettings = Readonly<Record<string, string>>;

export const SAMPLE_VERSION = "0.1.6";

export const SAMPLE_NEWER = "0.1.7";

export const SAMPLE_COMPUTER = "studio-mac";

export const SAMPLE_BARE_SETTINGS: KeptSettings = {
  language: "ko",
  chat_model: "claude-sonnet-5-5",
  summary_model: "claude-haiku-5-5",
};

export const SAMPLE_SETTINGS: KeptSettings = {
  assistant: "도토리",
  language: "ko",
  pc: "서재 PC",
  instructions: "",
  chat_model: "claude-sonnet-5-5",
  summary_model: "claude-haiku-5-5",
  api_key: "kept",
  "ask:notion": "every",
};

const NAME_LONGEST = 20;
const INSTRUCTIONS_LONGEST = 2000;

type Said = { readonly ko: string; readonly en: string };

const TITLES: Readonly<Record<SettingsPart, Said>> = {
  index: { ko: "설정", en: "Settings" },
  general: { ko: "일반", en: "General" },
  instructions: { ko: "지침", en: "Instructions" },
  model: { ko: "모델", en: "Models" },
  connectors: { ko: "연결", en: "Connections" },
  vault: { ko: "금고", en: "Vault" },
  about: { ko: "정보", en: "About" },
};

function inKept(kept: KeptSettings, said: Said): string {
  return kept["language"] === "en" ? said.en : said.ko;
}

function settingsRows(
  part: SettingsPart,
  kept: KeptSettings,
  bare: boolean,
): readonly SettingsRow[] {
  if (part === "index") {
    return (
      [
        "general",
        "instructions",
        "model",
        "connectors",
        "vault",
        "about",
      ] as const
    ).map((opened) => ({
      id: opened,
      label: inKept(kept, TITLES[opened]),
      under: null,
      value: { kind: "opens", part: opened },
    }));
  }
  if (part === "general") {
    return [
      {
        id: "assistant",
        label: inKept(kept, { ko: "이름", en: "Name" }),
        under: null,
        value: {
          kind: "text",
          text: kept["assistant"] ?? "",
          longest: NAME_LONGEST,
          lines: false,
          blank: "도토리",
        },
      },
      {
        id: "language",
        label: inKept(kept, { ko: "언어", en: "Language" }),
        under: null,
        value: {
          kind: "choice",
          chosen: kept["language"] ?? "ko",
          options: [
            { id: "ko", label: "한국어" },
            { id: "en", label: "English" },
          ],
        },
      },
      {
        id: "pc",
        label: inKept(kept, { ko: "이 PC", en: "This PC" }),
        under: null,
        value: {
          kind: "text",
          text: kept["pc"] ?? "",
          longest: NAME_LONGEST,
          lines: false,
          blank: SAMPLE_COMPUTER,
        },
      },
    ];
  }
  if (part === "instructions") {
    return [
      {
        id: "instructions",
        label: inKept(kept, TITLES.instructions),
        under: null,
        value: {
          kind: "text",
          text: kept["instructions"] ?? "",
          longest: INSTRUCTIONS_LONGEST,
          lines: true,
          blank: "",
        },
      },
    ];
  }
  if (part === "model") {
    return [
      ...(["chat_model", "summary_model"] as const).map((id) => ({
        id,
        label: inKept(
          kept,
          id === "chat_model"
            ? { ko: "대화 모델", en: "Chat model" }
            : { ko: "요약 모델", en: "Summary model" },
        ),
        under: null,
        value: {
          kind: "text" as const,
          text: kept[id] ?? "",
          longest: 200,
          lines: false,
          blank: "",
        },
      })),
      {
        id: "api_key",
        label: inKept(kept, { ko: "API 키", en: "API key" }),
        under: null,
        value: { kind: "secret", set: (kept["api_key"] ?? "") !== "" },
      },
    ];
  }
  if (part === "connectors") {
    return bare
      ? []
      : [
          {
            id: "telegram",
            label: "Telegram",
            under: null,
            value: {
              kind: "shown",
              text: inKept(kept, { ko: "연결돼 있어요", en: "Connected" }),
            },
          },
          {
            id: "ask:notion",
            label: "notion",
            under: inKept(kept, {
              ko: "다시 로그인해 주세요",
              en: "Sign in again",
            }),
            value: {
              kind: "choice",
              chosen: kept["ask:notion"] ?? "",
              options: [
                {
                  id: "auto",
                  label: inKept(kept, { ko: "자동 판단", en: "Automatic" }),
                },
                {
                  id: "never",
                  label: inKept(kept, { ko: "없음", en: "Nothing" }),
                },
                {
                  id: "changes",
                  label: inKept(kept, {
                    ko: "데이터 변경",
                    en: "Data changes",
                  }),
                },
                {
                  id: "every",
                  label: inKept(kept, { ko: "모든 작업", en: "Everything" }),
                },
              ],
            },
          },
        ];
  }
  if (part === "vault") {
    return bare
      ? []
      : [
          {
            id: "bank",
            label: "bank",
            under: null,
            value: { kind: "shown", text: "bank.example.com" },
          },
        ];
  }
  if (part === "about") {
    return [
      {
        id: "version",
        label: "dotori",
        under: null,
        value: { kind: "shown", text: SAMPLE_VERSION },
      },
      ...(bare
        ? []
        : [
            {
              id: "update",
              label: inKept(kept, {
                ko: `새 버전이 나왔어요 (${SAMPLE_NEWER})`,
                en: `A new version is out (${SAMPLE_NEWER})`,
              }),
              under: null,
              value: {
                kind: "link" as const,
                text: inKept(kept, { ko: "변경점", en: "What's new" }),
                url: `https://example.com/releases/${SAMPLE_NEWER}`,
              },
            },
          ]),
      {
        id: "license",
        label: inKept(kept, { ko: "라이선스", en: "License" }),
        under: null,
        value: { kind: "shown", text: "MIT OR Apache-2.0" },
      },
      {
        id: "source",
        label: inKept(kept, { ko: "소스 코드", en: "Source code" }),
        under: null,
        value: {
          kind: "link",
          text: "example.com/dotori",
          url: "https://example.com/dotori",
        },
      },
      {
        id: "issues",
        label: inKept(kept, { ko: "문제 알리기", en: "Report a problem" }),
        under: null,
        value: {
          kind: "link",
          text: "GitHub",
          url: "https://example.com/dotori/issues",
        },
      },
    ];
  }
  return [];
}

const EMPTY: Readonly<Partial<Record<SettingsPart, Said>>> = {
  connectors: {
    ko: "아직 연결한 메신저나 커넥터가 없어요",
    en: "No messenger or connector is set up yet.",
  },
  vault: {
    ko: "아직 금고에 맡긴 것이 없어요",
    en: "Nothing is kept in the vault yet.",
  },
};

export function settingsPage(
  part: SettingsPart,
  kept: KeptSettings,
  note: string | null,
  bare = false,
): SettingsPage {
  return {
    part,
    title: inKept(kept, TITLES[part]),
    rows: settingsRows(part, kept, bare),
    empty: inKept(kept, EMPTY[part] ?? { ko: "", en: "" }),
    note,
  };
}

export function settingsRefusal(row: string, value: string): string | null {
  const longest = row === "instructions" ? INSTRUCTIONS_LONGEST : NAME_LONGEST;
  if (value.trim().length <= longest) {
    return null;
  }
  return row === "instructions"
    ? `지침은 ${String(longest)}자까지 적을 수 있어요`
    : `이름은 ${String(longest)}자까지 쓸 수 있어요`;
}

export const SAMPLE_JOB_ASK = "맡김 샘플";

export const SAMPLE_JOB_TITLE = "이번 주 날씨 정리";

export const SAMPLE_JOB_ABOUT =
  "이번 주 서울 날씨를 찾아서 요일별로 정리해 달라고 했어요.";

export const SAMPLE_JOB_TOLD = "맡겼어요. 다 되면 알려 드릴게요.";

export const SAMPLE_JOB_STEPS: readonly string[] = [
  "'서울 이번 주 날씨'를 검색했어요",
  "weather.example에서 페이지를 열었어요",
  "'서울 미세먼지 예보'를 검색했어요",
  "날씨.md를 썼어요",
];

export const SAMPLE_JOB_BACK = "정리했어요. 목요일 오후에만 비가 와요.";

export const SAMPLE_JOB_STEP_MS = 1000;

const BACKLOG_OWNER = [
  "내일 아침 일곱 시에 깨워 줄래?",
  "이번 주 장보기 목록 정리해 줘",
  "주말에 비 와?",
  "지난번에 말한 책 제목이 뭐였지?",
];

const BACKLOG_ASSISTANT = [
  "네, 내일 아침 일곱 시에 알려 드릴게요.",
  "우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  "토요일 오후에 비 소식이 있어요. 일요일은 맑아요.",
  "‘바다로 가는 길’이었어요. 다 읽으면 다음 책도 골라 드릴게요.",
];

export type SampleSaid = {
  readonly speaker: "owner" | "assistant";
  readonly text: string;
};

export function sampleBacklog(count: number): readonly SampleSaid[] {
  return Array.from({ length: count }, (_, index) => {
    const pool = index % 2 === 0 ? BACKLOG_OWNER : BACKLOG_ASSISTANT;
    const text = pool[Math.floor(index / 2) % pool.length] ?? "";
    return {
      speaker: index % 2 === 0 ? "owner" : "assistant",
      text: `${String(index + 1)}. ${text}`,
    };
  });
}

export const SAMPLE_WRAP_ASK = "긴 답 샘플";

export const SAMPLE_WRAP_TEXT = [
  "네, 둘은 다른 일정이에요. 제가 하나로 묶어 적었어요.",
  "",
  "- 화요일 오후 세 시는 치과 정기 검진이에요.",
  "- 목요일 저녁 일곱 시는 동네 도서관 독서 모임이에요.",
  "",
  "앞으로 검진은 ‘병원’으로, 모임은 ‘도서관’으로 나눠 적을게요. 모임 장소가 바뀌면 알려 주세요. 바뀐 장소로 다시 적어 둘게요.",
].join("\n");

export const SAMPLE_WRAP_BLOCKS: readonly Block[] = [
  {
    kind: "line",
    words: plain("네, 둘은 다른 일정이에요. 제가 하나로 묶어 적었어요."),
  },
  { kind: "gap" },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: plain("화요일 오후 세 시는 치과 정기 검진이에요."),
  },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: plain("목요일 저녁 일곱 시는 동네 도서관 독서 모임이에요."),
  },
  { kind: "gap" },
  {
    kind: "line",
    words: plain(
      "앞으로 검진은 ‘병원’으로, 모임은 ‘도서관’으로 나눠 적을게요. 모임 장소가 바뀌면 알려 주세요. 바뀐 장소로 다시 적어 둘게요.",
    ),
  },
];

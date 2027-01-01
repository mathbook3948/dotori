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
  From,
  Block,
  Came,
  ConnectorList,
  ConnectorPreset,
  FactPage,
  FactRow,
  Figure,
  FormAsk,
  Hinted,
  MemoryList,
  MemoryPart,
  MemorySection,
  RoutineList,
  Run,
  SettingsOption,
  SiteIcon,
  SkillList,
  SkillPage,
  UsageReport,
  VaultList,
  Word,
  JobRan,
} from "./link";
import { encoded } from "../attach/base64";
import { plainBlocks } from "./blocks";
import type { PastLine } from "./link";
import { FIRST } from "../character.gen";

function run(
  text: string,
  bold = false,
  code = false,
  italic = false,
  strike = false,
  link: string | null = null,
): Run {
  return { text, bold, italic, strike, code, link };
}

function addressed(text: string): Run {
  const link = /^https?:\/\//u.test(text) ? text : null;
  return run(text, false, false, false, false, link);
}

export function sampleTyped(text: string): Block[] {
  return text.split("\n").map((line) => ({
    kind: "line",
    words: line
      .split(" ")
      .map((word) => (word === "" ? [] : [addressed(word)])),
  }));
}

function plain(text: string): Word[] {
  return text.split(" ").map((word) => [run(word)]);
}

export function sampleBody(text: string): readonly Block[] {
  return text
    .split("\n")
    .map((line) =>
      line === "" ? { kind: "gap" } : { kind: "line", words: plain(line) },
    );
}

function bold(text: string): Word[] {
  return text.split(" ").map((word) => [run(word, true)]);
}

function italic(text: string): Word[] {
  return text.split(" ").map((word) => [run(word, false, false, true)]);
}

function strike(text: string): Word[] {
  return text.split(" ").map((word) => [run(word, false, false, false, true)]);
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
  "- **오전 10시** *치과 예약*",
  "- 장보기: `우유`, 달걀",
  "  - 달걀은 한 판",
  "1. 보고서 마무리 ~~초안~~",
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
    words: [...bold("오전 10시"), ...italic("치과 예약")],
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
  {
    kind: "item",
    depth: 0,
    mark: "1.",
    words: [...plain("보고서 마무리"), ...strike("초안")],
  },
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

export const SAMPLE_CHANNEL_ASK = "가계부 앱을 시험 서버에 올려 줘";
export const SAMPLE_CHANNEL: From = { topic: "work", name: "가계부 앱 개발" };

export const SAMPLE_CHANNELS: readonly From[] = [
  SAMPLE_CHANNEL,
  { topic: "trip", name: "제주 여행" },
];
export const SAMPLE_CHANNEL_TOLD =
  "로그인 화면 시험이 모두 통과했어요. 이제 시험 서버에 올리려고 해요.";
export const SAMPLE_CHANNEL_CARD: Ask = {
  id: 21,
  title: "이 작업을 실행할까요?",
  settled: "명령 실행",
  rows: [
    {
      id: "0:목적",
      label: "목적",
      value: "시험 서버에 새 버전을 올려요",
      code: false,
    },
    { id: "1:명령", label: "명령", value: "./deploy.sh staging", code: true },
  ],
  cut: false,
  answerable: true,
  pc: "맥북",
};

export const SAMPLE_CARD_ASK = "허락 샘플";

export const SAMPLE_CARD: Ask = {
  id: 1,
  title: "이 작업을 실행할까요?",
  settled: "작업 실행",
  rows: [
    { id: "0:도구", label: "도구", value: "gmail send_email", code: false },
    {
      id: "1:목적",
      label: "목적",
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
  pc: null,
};

export const SAMPLE_SENT = "민아에게 메일을 보냈어요.";

export const SAMPLE_SHELL_ASK = "명령 샘플";

export const SAMPLE_SHELL: Ask = {
  id: 2,
  title: "이 작업을 실행할까요?",
  settled: "명령 실행",
  rows: [
    {
      id: "0:목적",
      label: "목적",
      value: "디스크 남은 공간을 봐요",
      code: false,
    },
    { id: "1:명령", label: "명령", value: "df -h /", code: true },
  ],
  cut: false,
  answerable: true,
  pc: "맥북",
};

export const SAMPLE_SHELL_CAME: Came = {
  note: null,
  said: "",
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

export const SAMPLE_LONG_ASK = "긴 결과 샘플";

const SAMPLE_WALNUTS = Array.from(
  { length: 4000 },
  (_, at) =>
    `walnut-${String(at + 1).padStart(4, "0")}  basket ${(at % 7) + 1}  dry`,
);

export const SAMPLE_LONG: Ask = {
  id: 3,
  title: "이 작업을 실행할까요?",
  settled: "명령 실행",
  rows: [
    { id: "0:목적", label: "목적", value: "호두를 세어요", code: false },
    {
      id: "1:명령",
      label: "명령",
      value: `${Array.from({ length: 20 }, (_, at) => `count --basket ${at + 1} --dry`).join("\n")}\ncount --sum`,
      code: true,
    },
  ],
  cut: false,
  answerable: true,
  pc: "맥북",
};

export const SAMPLE_LONG_CAME: Came = {
  note: null,
  said: "",
  body: [],
  outputs: [
    {
      id: "0:결과",
      label: "결과",
      text: `${SAMPLE_WALNUTS.join("\n")}\n4000 walnuts counted\n`,
    },
  ],
};

export const SAMPLE_LONG_SAID = "호두는 모두 4,000개예요.";

export const SAMPLE_FAILURE_ASK = "실패 샘플";

export const SAMPLE_FAILURE_DETAIL =
  '529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}';

export const SAMPLE_RETRIED = "다시 해 봤어요. 이번엔 답할 수 있어요.";

export const SAMPLE_GOT = "받았어요. 살펴볼게요.";

export const SAMPLE_FORM_ASK = "토큰 맡길게";

export const SAMPLE_FORM: FormAsk = {
  id: 2,
  title: "todoist 토큰을 입력해 주세요",
  lines: ["api.todoist.com에만 전송해요"],
  fields: [{ id: "value", label: "토큰이나 키", hidden: true }],
  keep: "저장",
  later: "나중에",
  onPc: false,
};

export const SAMPLE_PLUG_ASK = "노션 연결해 줘";

export const SAMPLE_PLUG: FormAsk = {
  id: 3,
  title: "notion 커넥터를 연결할까요?",
  lines: ["https://mcp.example.com/mcp"],
  fields: [],
  keep: "연결",
  later: "나중에",
  onPc: true,
  connector: true,
};

export const SAMPLE_PLUG_KEPT = "notion 커넥터를 연결했어요";

export const SAMPLE_FORM_KEPT = "todoist 토큰을 금고에 저장했어요";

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

export const SAMPLE_GLANCED_ROUTINES = 3;
export const SAMPLE_GLANCED_FACTS = 2;
export const SAMPLE_GLANCED_SKILLS = 3;
export const SAMPLE_LEARNED_DAY = "12월 19일";
export const SAMPLE_CHANGED_DAY = "어제";

export const SAMPLE_ROUTINES: RoutineList = {
  about:
    "정해 둔 시간에 도토리가 자동으로 하는 일이에요. 결과는 대화창에 표시되고, 루틴마다 정한 곳에도 보내요.",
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
      failed: "마지막 실행이 실패했어요. 대화창에서 이유를 물어보세요.",
      app: null,
    },
  ],
  broken: [],
  empty: {
    id: "empty",
    title: "아직 루틴이 없어요",
    hint: '대화창에서 "평일 아침 8시에 오늘 일정 알려 줘"처럼 부탁해 보세요',
  },
  failed: null,
};

export const SAMPLE_SKILLS: SkillList = {
  about:
    "도토리가 일하는 방법을 정리한 메모예요. 사이트를 이용하며 익힌 방법은 자동으로 저장하고, 다른 스킬은 승인을 받아 추가해요.",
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
    hint: '대화창에서 "경비 보고서 올리는 법을 스킬로 만들어 줘"처럼 부탁해 보세요',
  },
  failed: null,
};

export const SAMPLE_SITE_ICONS: readonly SiteIcon[] = [
  {
    site: "shop.example.com",
    picture: [
      "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAMAAACdt4HsAAAAYFBMVEXR4t6gxLy40818raKR",
      "urEtfGr9/v01g3IAAABjnZAAf38temgtfGpXlogec2AoemYufWxVqlWuzcZCiXnQ4t7b6eUA",
      "VVUA/wAA//8wf20tfGstgWwugGwvgG4vgm9tpJj8hVr1AAAAIHRSTlP///////7//QD/AjjG",
      "//8ZiQP/////AwEBVLk9V7fC/7+sF0IAAAGBSURBVHic7ZfZcoMwDEWdsngBDGHJnvD/f1nJ",
      "DE0bI7H4rcN9SOzgeyIvjCWhUBej1L3Kk4XKq7tS5uKsAj/A/nglUi4FwMjXw9kGwFGVz+Xu",
      "kfEswegAR5WttQ+IDAkCAtnkHwhGCWPKbX4klMaIk7pt9APhpk5CXTf7gXBV4pyHAPKzyHg/",
      "rI/lHmei4gD9V5q2MQeoBDMDCXZUW9BDcsHg23RUQw9iAAe0HuIOY9gCKMDYSWuTGhoRuZI0",
      "AH2Fe0UFkNZH0IC/tmCXNoJmvxoQuQCcJLJWA3AL5btNjiMftG+TjZmdpAAY9mHs9NDRWwDW",
      "zUEm2q3i9JElp1Bo/RO11IWmTvwUQKLG7z+dRYCmTknV/lJ6AEnb0187SwOY/0+nDtQnYCYA",
      "P4QdsAN2wA74xwBMBjj54z9/KHiAl2/5F4vuaHvnX7FTVxtci9OaSve4NG+RuERzgSDRZFPd",
      "eUA1l2zPAbLwdD+44AgueYKLruCyL7zwDC99w4vvoPL/G9tZXUUHhBU5AAAAAElFTkSuQmCC",
    ].join(""),
    reading: false,
  },
];

export const SAMPLE_VAULT: VaultList = {
  about: "저장한 값은 암호화해 보관하고, AI에게는 보여 주지 않아요",
  items: [
    {
      kind: "secret",
      id: "secret:bank",
      name: "bank",
      hosts: ["bank.example.com"],
      username: null,
      takesId: true,
      label: "토큰",
      detail: "입력한 주소에만 전송해요",
    },
    {
      kind: "site",
      id: "site:https://shop.example.com#a1",
      site: "책방",
      host: "shop.example.com",
      username: "reader@example.com",
      account: "reader@example.com",
      detail: "자동으로 로그인해요",
      trusted: true,
      canTrust: true,
    },
    {
      kind: "site",
      id: "site:https://github.com#b2",
      site: "GitHub",
      host: "github.com",
      username: "reader-example",
      account: "reader-example",
      detail: "로그인할 때마다 승인을 요청해요",
      trusted: false,
      canTrust: true,
    },
    {
      kind: "site",
      id: "site:https://example-team.slack.com#c3",
      site: "Slack (example-team)",
      host: "example-team.slack.com",
      username: "team@example.com",
      account: "team@example.com",
      detail: "로그인할 때마다 승인을 요청해요",
      trusted: false,
      canTrust: false,
    },
  ],
  empty: "아직 금고에 저장한 항목이 없어요",
  noMatch: "일치하는 항목이 없어요",
  note: null,
};

const SAMPLE_CONNECTOR_PNG = SAMPLE_SITE_ICONS[0]?.picture ?? null;

export const SAMPLE_CONNECTOR_ICONS: readonly SiteIcon[] = [
  {
    site: "connector:notion",
    picture: SAMPLE_CONNECTOR_PNG,
    reading: false,
  },
];

export const SAMPLE_MCP_ASKS: readonly SettingsOption[] = [
  { id: "auto", label: "자동 판단" },
  { id: "never", label: "없음" },
  { id: "changes", label: "데이터 변경" },
  { id: "every", label: "모든 작업" },
];

export const SAMPLE_MCP_ASKS_EN: readonly SettingsOption[] = [
  { id: "auto", label: "Automatic" },
  { id: "never", label: "Nothing" },
  { id: "changes", label: "Data changes" },
  { id: "every", label: "Everything" },
];

export const SAMPLE_SCRIPT_ASKS: readonly SettingsOption[] = [
  { id: "auto", label: "자동 판단" },
  { id: "changes", label: "데이터 변경" },
  { id: "every", label: "모든 작업" },
];

export const SAMPLE_SCRIPT_ASKS_EN: readonly SettingsOption[] = [
  { id: "auto", label: "Automatic" },
  { id: "changes", label: "Data changes" },
  { id: "every", label: "Everything" },
];

export const SAMPLE_CONNECTOR_PRESETS: readonly ConnectorPreset[] = [
  {
    id: "zapier",
    title: "Zapier",
    about: "여러 앱의 자동화 작업을 실행해요",
    address: "https://mcp.zapier.com/api/mcp/mcp",
    ask: "auto",
    pcOnly: false,
    tokenPage: "https://mcp.zapier.com",
  },
  {
    id: "firecrawl",
    title: "Firecrawl",
    about: "웹 페이지 본문을 깔끔하게 읽어 와요",
    address: "https://mcp.firecrawl.dev/mcp",
    ask: "never",
    pcOnly: false,
    tokenPage: "https://www.firecrawl.dev/app/api-keys",
  },
  {
    id: "context7",
    title: "Context7",
    about: "최신 라이브러리 문서를 찾아봐요",
    address: "https://mcp.context7.com/mcp",
    ask: "never",
    pcOnly: false,
    tokenPage: "https://context7.com/dashboard",
  },
  {
    id: "linear",
    title: "Linear",
    about: "이슈와 프로젝트 진행 상황을 관리해요",
    address: "https://mcp.linear.app/mcp",
    ask: "auto",
    pcOnly: true,
    tokenPage: null,
  },
  {
    id: "kakao",
    title: "카카오",
    about: "카카오톡과 지도, 캘린더를 연결해요",
    address: "https://playmcp.kakao.com/mcp",
    ask: "auto",
    pcOnly: true,
    tokenPage: null,
  },
];

export const SAMPLE_CONNECTORS: ConnectorList = {
  items: [
    {
      kind: "mcp",
      id: "mcp:notion",
      name: "notion",
      location: "https://mcp.notion.com/mcp",
      byProgram: false,
      address: "https://mcp.notion.com/mcp",
      program: "",
      args: "",
      multiPart: false,
      hasToken: false,
      asksToken: false,
      tokenPage: null,
      clientId: "",
      hasClientSecret: false,
      hasLogin: true,
      ask: "auto",
      askLabel: "자동 판단",
      icon: "connector:notion",
      status: {
        tone: "warn",
        text: "도구를 사용하려면 로그인이 필요해요",
        needsLogin: true,
      },
    },
    {
      kind: "mcp",
      id: "mcp:github",
      name: "github",
      location: "https://api.githubcopilot.com/mcp/",
      byProgram: false,
      address: "https://api.githubcopilot.com/mcp/",
      program: "",
      args: "",
      multiPart: false,
      hasToken: true,
      asksToken: true,
      tokenPage: "https://github.com/settings/personal-access-tokens",
      clientId: "",
      hasClientSecret: false,
      hasLogin: false,
      ask: "changes",
      askLabel: "데이터 변경",
      icon: null,
      status: null,
    },
    {
      kind: "script",
      id: "script:ownwork",
      name: "ownwork",
      description: "사내 근태와 휴가를 조회하고 신청해요",
      hosts: "work.example.com",
      ask: "changes",
      askLabel: "데이터 변경",
      status: null,
    },
    {
      kind: "broken",
      id: "broken:legacy_sync",
      name: "legacy_sync",
      status: "커넥터를 읽지 못했어요. 대화창에서 수정해 달라고 부탁해 보세요.",
    },
  ],
  presets: SAMPLE_CONNECTOR_PRESETS,
  mcpAsks: SAMPLE_MCP_ASKS,
  scriptAsks: SAMPLE_SCRIPT_ASKS,
  empty: "아직 연결한 커넥터가 없어요",
  noMatch: "일치하는 항목이 없어요",
  note: null,
  login: null,
  late: false,
};

function withMore<Row extends { readonly id: string; readonly name: string }>(
  rows: readonly Row[],
  more: number,
): readonly Row[] {
  const [first] = rows;
  if (first === undefined) {
    return rows;
  }
  const added = Array.from({ length: more }, (_, index) => ({
    ...first,
    id: `more-${String(index + 1)}`,
    name: `more-${String(index + 1)}`,
  }));
  return [...rows, ...added];
}

export function sampleSkills(more: number): SkillList {
  return { ...SAMPLE_SKILLS, skills: withMore(SAMPLE_SKILLS.skills, more) };
}

export function sampleRoutines(more: number): RoutineList {
  return {
    ...SAMPLE_ROUTINES,
    routines: withMore(SAMPLE_ROUTINES.routines, more),
  };
}

const SAMPLE_SKILL_TEXT =
  "## 순서\n\n1. 주문 내역에서 이번 달 주문을 열어요.\n2. 주문마다 영수증을 PDF로 받아요.\n3. `영수증/2026-12` 폴더에 날짜 순으로 넣어요.\n\n받지 못한 영수증은 주문 번호와 함께 알려 줘요.";

export const SAMPLE_REFUSED =
  "스킬 형식에 맞지 않아요. 본문을 수정해 다시 저장해 보세요.";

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

const SAMPLE_FACT_ROWS: readonly FactRow[] = [
  {
    id: "f5",
    text: "민아는 따뜻한 보리차를 좋아한다",
    learned: "오늘",
    subject: "민아",
  },
  {
    id: "f4",
    text: "치과 예약은 금요일 오전 10시 30분",
    learned: "오늘",
    subject: "",
  },
  { id: "f3", text: "회사는 판교로 옮겼다", learned: "어제", subject: "회사" },
  { id: "f0", text: "회사는 역삼에 있다", learned: "어제", subject: "회사" },
  {
    id: "f2",
    text: "주말마다 한강에서 자전거를 탄다",
    learned: "12월 17일",
    subject: "",
  },
  {
    id: "f1",
    text: "고양이 이름은 호두",
    learned: "12월 17일",
    subject: "호두",
  },
];

const SAMPLE_PARTS: readonly MemoryPart[] = [
  {
    id: "recent",
    name: "최근",
    about: "오늘 2개, 어제 2개",
    count: null,
    sections: [
      sampleSection("day-0", "day", "오늘", ["f5", "f4"]),
      sampleSection("day-1", "day", "어제", ["f3", "f0"]),
      sampleSection("day-2", "day", "12월 17일", ["f2", "f1"]),
    ],
  },
  {
    id: "work",
    name: "일",
    about: "회사",
    count: 2,
    sections: [
      {
        ...sampleSection("e1", "organization", "회사", ["f3", "f0"]),
        caption: "판교",
        names: [{ id: "a1", name: "우리 회사" }],
        groups: [
          {
            id: "거래처",
            name: "거래처",
            names: [{ id: "g1", name: "협력사" }],
          },
        ],
      },
    ],
  },
  {
    id: "people",
    name: "사람",
    about: "",
    count: 1,
    sections: [sampleSection("rest", "rest", "", ["f5"])],
  },
  {
    id: "life",
    name: "생활",
    about: "호두",
    count: 3,
    sections: [
      sampleSection("e2", "thing", "호두", ["f1"]),
      sampleSection("rest", "rest", "그 밖", ["f4", "f2"]),
    ],
  },
];

function sampleSection(
  id: string,
  kind: string,
  name: string,
  facts: readonly string[],
): MemorySection {
  const wanted = new Set(facts);
  return {
    id,
    kind,
    name,
    caption: "",
    names: [],
    groups: [],
    members: [],
    facts: SAMPLE_FACT_ROWS.filter((row) => wanted.has(row.id)).map((row) =>
      kind === "day" ? row : { ...row, subject: "" },
    ),
  };
}

export const SAMPLE_MEMORY: MemoryList = {
  query: "",
  facts: SAMPLE_FACT_ROWS,
  parts: SAMPLE_PARTS,
  empty: { id: "empty", title: "아직 기억이 없어요", hint: "" },
  failed: null,
};

export const SAMPLE_NO_MATCH: Hinted = {
  id: "empty",
  title: "일치하는 기억이 없어요",
  hint: "",
};

export const SAMPLE_FACTS: ReadonlyMap<string, FactPage> = new Map([
  [
    "f3",
    {
      id: "f3",
      text: "회사는 판교로 옮겼다",
      learned: "12월 19일",
      heard: [
        {
          id: "r3",
          text: "다음 달부터 판교 사무실로 출근해",
          channel: "telegram",
          at: "12월 10일 오전 12:12",
        },
        {
          id: "r4",
          text: "판교로 옮기고 나서 출근이 30분 줄었어",
          channel: null,
          at: "12월 18일 오후 12:40",
        },
      ],
      around: [
        {
          id: "0:f0",
          label: "이전 기억",
          text: "회사는 역삼에 있다",
          when: "3월 2일 ~ 12월 10일",
          opens: "f0",
          undo: null,
        },
        {
          id: "1:f6",
          label: "합친 기억",
          text: "판교 사무실로 출근한다",
          when: "12월 18일",
          opens: null,
          undo: { fact: "f6", label: "분리" },
        },
      ],
    },
  ],
  [
    "f0",
    {
      id: "f0",
      text: "회사는 역삼에 있다",
      learned: "12월 19일",
      heard: [
        {
          id: "r0",
          text: "역삼역 앞 회사까지 걸어서 10분이야",
          channel: null,
          at: "12월 9일 오후 11:30",
        },
      ],
      around: [
        {
          id: "0:f3",
          label: "새 기억",
          text: "회사는 판교로 옮겼다",
          when: "12월 10일",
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
        id: "0:claude-sonnet-5-6",
        first: true,
        name: "claude-sonnet-5-6",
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
      {
        id: "2:deepseek/deepseek-v4.1-flash-santa",
        first: false,
        name: "deepseek/deepseek-v4.1-flash-santa",
        figures: figures(["1,100,000", "9,800,000", "250,000", "100,000"]),
        total: "1,125만 토큰",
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
  empty: "아직 사용한 토큰이 없어요",
  total: "",
  totals: [],
  bars: [],
  models: { title: "", rows: [] },
  works: { title: "", rows: [] },
};

export const SAMPLE_JOB_ASK = "맡김 샘플";

export const SAMPLE_JOB_LIMIT_ASK = "한도 샘플";

export const SAMPLE_JOB_TITLE = "이번 주 날씨 정리";

export const SAMPLE_JOB_BRIEF =
  "이번 주 서울 날씨를 검색해서 요일별로 최고 기온, 최저 기온, 비 소식을 정리해 줘. 출처는 기상청을 먼저 보고, 결과는 표 하나로 돌려줘.";

export const SAMPLE_JOB_RAN: JobRan = {
  pc: "맥북",
  agent: "claude-code",
  provider: "Claude Code",
  model: "claude-sonnet-5-6",
};

export const SAMPLE_JOB_TOLD = "맡겼어요. 다 되면 알려 드릴게요.";

export const SAMPLE_JOB_STEPS: readonly string[] = [
  "'서울 이번 주 날씨'를 검색했어요",
  "weather.example에서 페이지를 열었어요",
  "'서울 미세먼지 예보'를 검색했어요",
  "날씨.md를 작성했어요",
];

export const SAMPLE_JOB_BACK = "정리했어요. 목요일 오후에만 비가 와요.";

export const SAMPLE_JOB_LIMITED =
  "맡긴 작업이 사용 한도에 걸려서 멈췄어요. 한도가 풀리면 이어서 할 수 있어요.";

export const SAMPLE_LIMIT_MS = 2 * 60 * 60 * 1000;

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

export const SAMPLE_QUOTE_ASK = "인용 샘플";

export const SAMPLE_QUOTE_TEXT =
  "회의 자료는 세 가지로 나눴어요. 1번은 지난달 매출, 2번은 고객 문의 요약, 3번은 다음 달 일정이에요.";

export const SAMPLE_QUOTE_ANSWERS: readonly string[] = [
  "ㅇㅇ",
  "리뷰는 했어?",
  "2번 구체적으로 뭔지 알려 줘",
  "2번부터 다듬고, 다 되면 1번이랑 3번도 같은 방식으로 다듬어서 하나로 합쳐 줘",
];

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

const PAST_START = Date.UTC(2026, 10, 3, 1, 0);
const PAST_STEP = 7 * 60 * 60 * 1000;

const PAST_SAID: readonly string[] = [
  "다음 달 가족 여행 숙소 좀 알아봐 줘",
  "제주 서쪽에 조용한 독채 숙소 세 곳을 골랐어요. 가격과 위치를 정리해 드릴게요.",
  "두 번째 숙소로 하자",
  "두 번째 숙소를 3박으로 잡아 뒀어요. 확인 메일이 오면 알려 드릴게요.",
  "렌터카도 필요할까?",
  "숙소가 버스 정류장에서 멀어서 렌터카가 있는 편이 좋아요. 공항에서 받는 걸로 알아볼까요?",
  "응 작은 차로",
  "공항에서 받는 경차를 3박 4일로 예약했어요.",
  "화분 물 주는 날이 언제였지",
  "거실 화분은 토요일마다 물을 줘요. 지난 토요일에는 주셨다고 하셨어요.",
  "이번 주 장 볼 것 적어 줘",
  "달걀, 두부, 대파, 우유를 적어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  "여행 가서 먹을 식당도 찾아 줘",
  "숙소 근처 해물 식당 두 곳과 국숫집 한 곳을 찾았어요. 여행 둘째 날 저녁으로 한 곳을 잡아 둘까요?",
  "국숫집은 점심에 가자",
  "네, 국숫집은 둘째 날 점심으로 적어 둘게요.",
];

export const SAMPLE_PAST_NEAR = 3;
export const SAMPLE_FOUND_DAY = "11월 5일";
export const SAMPLE_FOUND_NONE = "일치하는 대화가 없어요";

export const SAMPLE_PAST: readonly PastLine[] = PAST_SAID.map((text, n) => ({
  id: `p${String(n)}`,
  nth: 0,
  line: {
    id: `p${String(n)}:0`,
    speaker: n % 2 === 0 ? "owner" : "assistant",
    origin: null,
    text,
    files: [],
    blocks: plainBlocks(text),
    at: PAST_START + n * PAST_STEP,
    quote: null,
  },
}));

export const SAMPLE_PAST_NEWEST: readonly PastLine[] = SAMPLE_PAST.flatMap(
  (_, n, all) => {
    const said = all[all.length - 1 - n];
    return said === undefined ? [] : [said];
  },
);

export const SAMPLE_LINK_ASK = "링크 샘플";
export const SAMPLE_LINK_PAGE = "https://example.com/menu";
export const SAMPLE_LINK_ADDRESS = "https://example.com/cafe/seoul";
export const SAMPLE_LINK_CODE = "https://example.com/v2";

function linked(text: string, link: string, code = false): Word[] {
  const parts = code ? [text] : text.split(" ");
  return parts.map((word) => [run(word, false, code, false, false, link)]);
}

export const SAMPLE_LINK_TEXT = [
  "치과 근처에서 갈 만한 곳이에요.",
  "",
  `- **도토리 식당**: [메뉴와 예약 안내](${SAMPLE_LINK_PAGE}) 페이지에서 예약할 수 있어요.`,
  `- **숲길 카페**: ${SAMPLE_LINK_ADDRESS} 에 영업시간이 있어요.`,
  `- 앱은 [\`v2.4.1\`](${SAMPLE_LINK_CODE}) 이상이면 돼요.`,
].join("\n");

export const SAMPLE_LINK_BLOCKS: readonly Block[] = [
  { kind: "line", words: plain("치과 근처에서 갈 만한 곳이에요.") },
  { kind: "gap" },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: [
      [run("도토리", true)],
      [run("식당", true), run(":")],
      ...linked("메뉴와 예약 안내", SAMPLE_LINK_PAGE),
      ...plain("페이지에서 예약할 수 있어요."),
    ],
  },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: [
      [run("숲길", true)],
      [run("카페", true), run(":")],
      ...linked(SAMPLE_LINK_ADDRESS, SAMPLE_LINK_ADDRESS),
      ...plain("에 영업시간이 있어요."),
    ],
  },
  {
    kind: "item",
    depth: 0,
    mark: "•",
    words: [
      ...plain("앱은"),
      ...linked("v2.4.1", SAMPLE_LINK_CODE, true),
      ...plain("이상이면 돼요."),
    ],
  },
];

export const SAMPLE_CODE_ASK = "코드 샘플";

function coded(text: string): Word[] {
  return text.split(/ (?=(?:[^`]*`[^`]*`)*[^`]*$)/u).map((word) =>
    word
      .split("`")
      .map((part, at) =>
        at % 2 === 1 ? run(part, false, true) : addressed(part),
      )
      .filter((part) => part.text !== ""),
  );
}

const CODE_LINE = "가게 앱 `v2.4.1`을 올렸어요. `main`은 그대로예요.";

const CODE_ITEMS = [
  "빵집 `4f1c2ab`, 꽃집 `90be7d1`, 책방 `c03da58`, 찻집 `7ae61f4`, 문구점 `e5520b9`",
  "`feature/spring-menu` 브랜치는 남겨 뒀어요.",
  "`menu`는 원래 `1d94c7e`로 최신이에요.",
  "사진은 `C:\\Users\\Mina\\Pictures\\<가게>\\spring-menu-final.png`에 있어요.",
  "`npm run build -- --mode production --out dist`로 다시 만들 수 있어요.",
];

const CODE_HEAD = "`menu` 정리";

const CODE_ROWS = [
  ["`price`", "값 `won`"],
  ["`soldOut`", "`true`면 숨겨요"],
  [
    "https://example.com/menus/spring/2026/saturday",
    "`springMenuReservationNotice`",
  ],
];

export const SAMPLE_CODE_TEXT = [
  CODE_LINE,
  "",
  ...CODE_ITEMS.map((item) => `- ${item}`),
  "",
  ["##", CODE_HEAD].join(" "),
  "",
  "| 이름 | 뜻 |",
  "|:--|:--|",
  ...CODE_ROWS.map((row) => `| ${row.join(" | ")} |`),
].join("\n");

export const SAMPLE_CODE_BLOCKS: readonly Block[] = [
  { kind: "line", words: coded(CODE_LINE) },
  { kind: "gap" },
  ...CODE_ITEMS.map((item): Block => ({
    kind: "item",
    depth: 0,
    mark: "•",
    words: coded(item),
  })),
  { kind: "gap" },
  { kind: "heading", words: coded(CODE_HEAD) },
  { kind: "gap" },
  {
    kind: "table",
    columns: ["start", "start"],
    head: [plain("이름"), plain("뜻")],
    rows: CODE_ROWS.map((row) => row.map(coded)),
  },
];

export const SAMPLE_FILES_ASK = "파일 샘플";
export const SAMPLE_FILES_TEXT = "정리했어요. 표와 그래프를 같이 보내 드려요.";
export const SAMPLE_FILES: readonly string[] = ["그래프.png", "보고서.pdf"];
export const SAMPLE_PICTURES_ASK = "사진 여러 장 샘플";
export const SAMPLE_PICTURES: readonly string[] = [
  "월별.png",
  "주별.png",
  "보고서.pdf",
  "일별.png",
];
export const SAMPLE_CHART =
  "iVBORw0KGgoAAAANSUhEUgAAAUAAAADIBAMAAABrKiWYAAAAGFBMVEX7+vjwqFzr6eRaUEawYB4AAAAAAAAAAADgNEdrAAABmElEQVR42u3YQU6DQBQGYKAs3FlvQDxJD256FEO8QNmaNNSVBtIWa4HhVb5/NW+SJp+vTH1DlomIiIjImpN31q9hVG39s9xE9GX5c/O9LLLzVYBcYlWhHr3qDFjEOhtRXQPSKhisergOAgICAq4UWPbLlz99+NToICAgIGDiH+qDDgICAgIC3gmsg8Hqh+tgG8vVnj+DdchvuANsQzaw+wy+B/LVmYiIiIjIQyRfnlDuOsVbwIv77moRA1gOVCGAu8HSyyNAQEBAwP8OLGeZ4bad4hCwg9urRQxgPuVIXMzdwLEtdIoBAQEBAY1by05hKTt41xSWEHjfFFYs1MCbW+gUAwKu5D/JlFfxWTo45VV8DuCkV/E5gJNexZ1iQEBAQEDAyS7uCaawcR1MMIWNAqaYworJGjhTC51iQEBAQMCVjVvLvca6sYMJBqhRwAVfY90GTDFAOcWAgICAgICAgICAgICAgICAgICAgGmy6ZefT72ySbD9UfW298MdPF2u5tw+9raPv3Sw/2c2SbZ7LdxnIiIiIpIyX8RcPTfqc5QpAAAAAElFTkSuQmCC";

import type { ScreenSaid } from "../browser/screen";
export type Speaker = "owner" | "assistant";

export type Quote = {
  readonly by: Speaker;
  readonly text: string;
  readonly at: number;
  readonly saidIn?: { readonly channel: string; readonly place: string };
};

export type Run = {
  readonly text: string;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly strike: boolean;
  readonly code: boolean;
  readonly link: string | null;
};

export type Word = readonly Run[];

export type Cell = readonly Word[];

export type Align = "start" | "center" | "end";

export type Block =
  | { readonly kind: "gap" }
  | { readonly kind: "line"; readonly words: readonly Word[] }
  | { readonly kind: "heading"; readonly words: readonly Word[] }
  | {
      readonly kind: "item";
      readonly depth: number;
      readonly mark: string;
      readonly words: readonly Word[];
    }
  | { readonly kind: "code"; readonly lines: readonly string[] }
  | {
      readonly kind: "table";
      readonly columns: readonly Align[];
      readonly head: readonly Cell[];
      readonly rows: readonly (readonly Cell[])[];
    };

export type Origin = {
  readonly channel: string;
  readonly place: string;
  readonly alsoTo: string | null;
  readonly label?: string | null;
};

export type Line = {
  readonly id: string;
  readonly speaker: Speaker;
  readonly origin: Origin | null;
  readonly text: string;
  readonly files: readonly SentFile[];
  readonly blocks: readonly Block[];
  readonly at: number;
  readonly quote: Quote | null;
  readonly from?: From;
};

export function retold(line: Line, to: Partial<Omit<Line, "blocks">>): Line {
  const { id, speaker, origin, text, files, at, quote, from } = line;
  return {
    id,
    speaker,
    origin,
    text,
    files,
    at,
    quote,
    ...(from === undefined ? {} : { from }),
    ...to,
    get blocks() {
      return line.blocks;
    },
  };
}

export type From = { readonly topic: string; readonly name: string };

export type SentFile = { readonly id: string; readonly name: string };

export type Carried = {
  readonly id: string;
  readonly name: string;
  readonly data: string;
};

export type KnownPc = {
  readonly key: string;
  readonly name: string;
  readonly address: string | null;
};

export const CARRIED_MOST = 24 * 1024 * 1024;

export type AskPart =
  "tool" | "lead" | "name" | "code_name" | "about" | "paths" | "records";

export type AskRow = {
  readonly id: string;
  readonly label: string;
  readonly value: string;
  readonly code: boolean;
  readonly part?: AskPart;
};

export type Ask = {
  readonly id: number;
  readonly title: string;
  readonly settled: string;
  readonly rows: readonly AskRow[];
  readonly cut: boolean;
  readonly answerable: boolean;
  readonly pc: string | null;
  readonly at?: number;
};

export type Tone = "quiet" | "warn" | "danger";

export type Note = { readonly text: string; readonly tone: Tone };

export type Output = {
  readonly id: string;
  readonly label: string;
  readonly text: string;
};

export type Came = {
  readonly note: Note | null;
  readonly said: string;
  readonly body: readonly Block[];
  readonly outputs: readonly Output[];
};

export type FormField = {
  readonly id: string;
  readonly label: string;
  readonly hidden: boolean;
};

export type Persona = {
  readonly name: string;
  readonly language: string;
  readonly kind: string;
  readonly texture: string;
  readonly body: string;
  readonly top: string;
  readonly theme?: string;
  readonly look?: string;
};

export type FormAsk = {
  readonly id: number;
  readonly title: string;
  readonly lines: readonly string[];
  readonly fields: readonly FormField[];
  readonly keep: string;
  readonly later: string;
  readonly onPc: boolean;
  readonly connector?: boolean;
};

export type Thread =
  | { readonly kind: "untitled" }
  | { readonly kind: "titled"; readonly title: string };

export type Room =
  | { readonly kind: "direct" }
  | {
      readonly kind: "shared";
      readonly group: string | null;
      readonly name: string;
      readonly thread: Thread | null;
    };

export const ROUTINE = "routine";
export const TOPIC = "topic";

export type RoutineRow = {
  readonly id: string;
  readonly name: string;
  readonly about: string;
  readonly under: string;
  readonly next: string | null;
  readonly on: boolean;
  readonly failed: string | null;
  readonly app: string | null;
};

export type Hinted = {
  readonly id: string;
  readonly title: string;
  readonly hint: string;
};

export type Glimpse = {
  readonly id: string;
  readonly title: string;
  readonly under: string | null;
};

export type Glance = {
  readonly coming: readonly Glimpse[];
  readonly learned: readonly Glimpse[];
  readonly changed: readonly Glimpse[];
};

export type Mark = { readonly from: number; readonly to: number };

export type Hit = {
  readonly id: string;
  readonly record: string;
  readonly nth: number;
  readonly who: string;
  readonly text: string;
  readonly marks: readonly Mark[];
  readonly day: string | null;
  readonly topic?: string | null;
  readonly channel?: string | null;
};

export type Finds = {
  readonly hits: readonly Hit[];
  readonly next: string | null;
  readonly none: string;
  readonly failed: string | null;
};

export type Toward = "around" | "before" | "after";

export type PastLine = {
  readonly id: string;
  readonly nth: number;
  readonly line: Line;
};

export type PastRun = {
  readonly lines: readonly PastLine[];
  readonly older: string | null;
  readonly newer: string | null;
  readonly failed: string | null;
};

export type RoutineList = {
  readonly about: string;
  readonly routines: readonly RoutineRow[];
  readonly broken: readonly Hinted[];
  readonly empty: Hinted;
  readonly failed: string | null;
};

export type SkillRow = {
  readonly id: string;
  readonly name: string;
  readonly summary: string;
  readonly files: number;
  readonly site: string | null;
};

export type SiteIcon = {
  readonly site: string;
  readonly picture: string | null;
  readonly reading: boolean;
};

export type SkillList = {
  readonly about: string;
  readonly skills: readonly SkillRow[];
  readonly broken: readonly Hinted[];
  readonly empty: Hinted;
  readonly failed: string | null;
};

export type SkillFile = {
  readonly id: string;
  readonly path: string;
  readonly text: string;
  readonly last: boolean;
};

export type SkillPage = {
  readonly name: string;
  readonly description: string;
  readonly site: string | null;
  readonly body: readonly Block[];
  readonly text: string;
  readonly base: string;
  readonly files: readonly SkillFile[];
};

export type FactRow = {
  readonly id: string;
  readonly text: string;
  readonly learned: string;
  readonly subject: string;
};

export type HeadingName = { readonly id: string; readonly name: string };

export type HeadingGroup = {
  readonly id: string;
  readonly name: string;
  readonly names: readonly HeadingName[];
};

export type MemorySection = {
  readonly id: string;
  readonly kind: string;
  readonly name: string;
  readonly caption: string;
  readonly names: readonly HeadingName[];
  readonly groups: readonly HeadingGroup[];
  readonly members: readonly HeadingName[];
  readonly facts: readonly FactRow[];
};

export type MemoryPart = {
  readonly id: string;
  readonly name: string;
  readonly about: string;
  readonly count: number | null;
  readonly sections: readonly MemorySection[];
};

export type MemoryList = {
  readonly query: string;
  readonly facts: readonly FactRow[];
  readonly parts: readonly MemoryPart[];
  readonly empty: Hinted;
  readonly failed: string | null;
};

export type Heard = {
  readonly id: string;
  readonly text: string;
  readonly channel: string | null;
  readonly at: string;
};

export type Around = {
  readonly id: string;
  readonly label: string;
  readonly text: string;
  readonly when: string;
  readonly opens: string | null;
  readonly undo: Undo | null;
};

export type Undo = {
  readonly fact: string;
  readonly label: string;
};

export type FactPage = {
  readonly id: string;
  readonly text: string;
  readonly learned: string;
  readonly heard: readonly Heard[];
  readonly around: readonly Around[];
};

export type UsageSpan = "today" | "week" | "month" | "all";

export type SettingsPart =
  | "index"
  | "general"
  | "instructions"
  | "model"
  | "connectors"
  | "vault"
  | "about"
  | "profile"
  | "desk"
  | "desk_model"
  | "messengers"
  | "sub_sessions"
  | "devices";

export type SettingsOption = {
  readonly id: string;
  readonly label: string;
  readonly also?: string;
  readonly about?: string;
  readonly usual?: boolean;
};

export type SettingsValue =
  | {
      readonly kind: "text";
      readonly text: string;
      readonly longest: number;
      readonly lines: boolean;
      readonly blank: string;
      readonly digits: boolean;
    }
  | {
      readonly kind: "choice";
      readonly chosen: string;
      readonly options: readonly SettingsOption[];
      readonly blank: string;
      readonly longest: number | null;
    }
  | { readonly kind: "secret"; readonly set: boolean; readonly blank?: string }
  | { readonly kind: "shown"; readonly text: string; readonly about?: string }
  | { readonly kind: "link"; readonly text: string; readonly url: string }
  | { readonly kind: "opens"; readonly part: SettingsPart }
  | { readonly kind: "switch"; readonly on: boolean }
  | {
      readonly kind: "track";
      readonly chosen: string;
      readonly options: readonly SettingsOption[];
    }
  | {
      readonly kind: "themes";
      readonly chosen: string;
      readonly options: readonly ThemeOption[];
    }
  | {
      readonly kind: "character";
      readonly worn: Dress;
      readonly rows: readonly DressRow[];
    }
  | { readonly kind: "steps"; readonly steps: readonly (readonly Piece[])[] }
  | { readonly kind: "copied"; readonly text: string }
  | {
      readonly kind: "devices";
      readonly items: readonly LinkedDevice[];
      readonly invite: DeviceInvite | null;
      readonly note: { readonly text: string; readonly good: boolean } | null;
    }
  | {
      readonly kind: "runners";
      readonly items: readonly Runner[];
      readonly kinds: readonly SettingsOption[];
      readonly form: RunnerForm | null;
    };

export type DeviceLink = "linked" | "away" | "other_version";

export type LinkedDevice = {
  readonly id: string;
  readonly name: string;
  readonly address: string;
  readonly browser: boolean;
  readonly state: string;
  readonly link: DeviceLink;
};

export type InviteWay = {
  readonly id: string;
  readonly label: string;
  readonly address: string;
};

export type DeviceInvite = {
  readonly code: string;
  readonly qr: { readonly side: number; readonly path: string } | null;
  readonly said: string;
  readonly guest: string;
  readonly guests: readonly SettingsOption[];
  readonly way: string;
  readonly ways: readonly InviteWay[];
};

export type RunnerNote = {
  readonly text: string;
  readonly tone: "quiet" | "warn" | "danger";
};

export type Runner = {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly model: string | null;
  readonly account: string;
  readonly state: RunnerNote | null;
};

export type RunnerAccount = {
  readonly id: string;
  readonly name: string;
  readonly chosen: boolean;
  readonly state: RunnerNote | null;
};

export type RunnerLogin = {
  readonly said: string;
  readonly url: string;
  readonly shown: string;
  readonly code: string;
  readonly takesCode: boolean;
};

export type RunnerForm = {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly model: string;
  readonly models: readonly SettingsOption[];
  readonly accounts: readonly RunnerAccount[] | null;
  readonly skips: boolean | null;
  readonly login: RunnerLogin | null;
  readonly note: string | null;
};

export type Piece = { readonly text: string; readonly url: string };

export type ThemeSide = {
  readonly canvas: string;
  readonly line: string;
  readonly primary: string;
};

export type ThemeOption = {
  readonly id: string;
  readonly label: string;
  readonly light: ThemeSide;
  readonly dark: ThemeSide;
};

export type Dress = {
  readonly id: string;
  readonly kind: string;
  readonly texture: string;
  readonly body: string;
  readonly top: string;
};

export type DressRow = {
  readonly id: string;
  readonly name: string;
  readonly paints: "" | "body" | "top";
  readonly choices: readonly Dress[];
};

export type SettingsRow = {
  readonly id: string;
  readonly label: string;
  readonly under: string | null;
  readonly group: string;
  readonly groupAbout?: string;
  readonly hint?: readonly Piece[];
  readonly status?: ConnectorStatus | null;
  readonly value: SettingsValue;
};

export type SettingsPage = {
  readonly part: SettingsPart;
  readonly title: string;
  readonly about?: string;
  readonly rows: readonly SettingsRow[];
  readonly empty: string;
  readonly note: string | null;
  readonly late: boolean;
};

export type VaultField = "hosts" | "value" | "label" | "id";

export type VaultNote = {
  readonly item: string | null;
  readonly field: VaultField | null;
  readonly text: string;
};

export type VaultItem =
  | {
      readonly kind: "secret";
      readonly id: string;
      readonly name: string;
      readonly hosts: readonly string[];
      readonly username: string | null;
      readonly takesId: boolean;
      readonly label: string;
      readonly detail: string;
    }
  | {
      readonly kind: "site";
      readonly id: string;
      readonly site: string;
      readonly host: string;
      readonly username: string | null;
      readonly account: string;
      readonly detail: string;
      readonly trusted: boolean;
      readonly canTrust: boolean;
    };

export type VaultList = {
  readonly about: string;
  readonly items: readonly VaultItem[];
  readonly empty: string;
  readonly noMatch: string;
  readonly note: VaultNote | null;
};

export type ConnectorTone = "warn" | "danger";

export type ConnectorStatus = {
  readonly tone: ConnectorTone;
  readonly text: string;
  readonly needsLogin: boolean;
};

export type ConnectorField = "name" | "where" | "token" | "client";

export type ConnectorNote = {
  readonly item: string | null;
  readonly field: ConnectorField | null;
  readonly text: string;
};

export type ConnectorPreset = {
  readonly id: string;
  readonly title: string;
  readonly about: string;
  readonly address: string;
  readonly ask: string;
  readonly pcOnly: boolean;
  readonly tokenPage: string | null;
};

export type ConnectorItem =
  | {
      readonly kind: "mcp";
      readonly id: string;
      readonly name: string;
      readonly location: string;
      readonly byProgram: boolean;
      readonly address: string;
      readonly program: string;
      readonly args: string;
      readonly multiPart: boolean;
      readonly hasToken: boolean;
      readonly asksToken: boolean;
      readonly tokenPage: string | null;
      readonly clientId: string;
      readonly hasClientSecret: boolean;
      readonly hasLogin: boolean;
      readonly ask: string;
      readonly askLabel: string;
      readonly icon: string | null;
      readonly status: ConnectorStatus | null;
    }
  | {
      readonly kind: "script";
      readonly id: string;
      readonly name: string;
      readonly description: string;
      readonly hosts: string;
      readonly ask: string;
      readonly askLabel: string;
      readonly status: ConnectorStatus | null;
    }
  | {
      readonly kind: "broken";
      readonly id: string;
      readonly name: string;
      readonly status: string;
    };

export type Outcome = {
  readonly said: string;
  readonly under: string;
  readonly card: number | null;
  readonly connector: boolean;
};

export type ConnectorLogin = {
  readonly item: string;
  readonly fromForm: boolean;
  readonly going: boolean;
  readonly said: string;
  readonly alarm: boolean;
  readonly url: string;
  readonly shown: string;
  readonly asksClient: boolean;
};

export type LoginStep =
  | {
      readonly kind: "start";
      readonly name: string;
      readonly clientId: string;
      readonly clientSecret: string;
    }
  | { readonly kind: "card"; readonly id: number }
  | { readonly kind: "back"; readonly address: string }
  | { readonly kind: "cancel" };

export type ConnectorList = {
  readonly items: readonly ConnectorItem[];
  readonly presets: readonly ConnectorPreset[];
  readonly mcpAsks: readonly SettingsOption[];
  readonly scriptAsks: readonly SettingsOption[];
  readonly empty: string;
  readonly noMatch: string;
  readonly note: ConnectorNote | null;
  readonly login: ConnectorLogin | null;
  readonly late: boolean;
};

export type AddConnectorInput = {
  readonly preset: string | null;
  readonly name: string;
  readonly byProgram: boolean;
  readonly address: string;
  readonly program: string;
  readonly args: string;
  readonly token: string;
  readonly clientId: string;
  readonly clientSecret: string;
  readonly ask: string;
  readonly signsIn: boolean;
};

export type ChangeConnectorInput = {
  readonly was: string;
  readonly name: string;
  readonly byProgram: boolean;
  readonly address: string;
  readonly program: string;
  readonly args: string;
  readonly token: string;
  readonly clientId: string;
  readonly clientSecret: string;
  readonly ask: string;
  readonly signsIn: boolean;
};

export type SpanName = {
  readonly id: UsageSpan;
  readonly span: UsageSpan;
  readonly label: string;
};

export type Figure = {
  readonly id: string;
  readonly label: string;
  readonly value: string;
};

export type UsageBar = {
  readonly id: string;
  readonly name: string;
  readonly count: string;
  readonly height: number;
};

export type CountedRow = {
  readonly id: string;
  readonly first: boolean;
  readonly name: string;
  readonly figures: readonly Figure[];
  readonly total: string;
};

export type Counted = {
  readonly title: string;
  readonly rows: readonly CountedRow[];
};

export type UsageReport = {
  readonly span: UsageSpan;
  readonly spans: readonly SpanName[];
  readonly empty: string | null;
  readonly total: string;
  readonly totals: readonly Figure[];
  readonly bars: readonly UsageBar[];
  readonly models: Counted;
  readonly works: Counted;
};

export type Preview = {
  readonly tag: string;
  readonly title: string;
  readonly body: string;
};

export type Pusher = "apple" | "google";

export type Seat = {
  readonly address: string;
  readonly seal: string;
  readonly pusher: Pusher;
};

export type JobEnd = {
  readonly at: number;
  readonly finished: boolean;
  readonly stopped?: boolean;
  readonly noModel?: boolean;
  readonly limit?: JobLimit | null;
};

export type JobLimit = {
  readonly resets: number | null;
};

export type JobRan = {
  readonly pc: string;
  readonly agent: string;
  readonly provider: string;
  readonly model: string | null;
};

export type Job = {
  readonly id: string;
  readonly title: string;
  readonly brief: string;
  readonly at: number;
  readonly ended: JobEnd | null;
  readonly ran: JobRan | null;
};

export type JobStep = {
  readonly id: string;
  readonly at: number;
  readonly said: string;
};

export type JobNow = {
  readonly id: string;
  readonly started: number;
  readonly steps: readonly JobStep[];
  readonly count: number;
  readonly ended: JobEnd | null;
  readonly ran: JobRan | null;
};

export type Failure =
  | "key"
  | "missing"
  | "busy"
  | "unreachable"
  | "unfinished"
  | "no_agent"
  | "other";

export type TopicInfo = {
  readonly id: string;
  readonly name: string;
  readonly preview: string | null;
  readonly lastAt: number | null;
  readonly unread: boolean;
  readonly instructions: string;
};

export type AskedPage =
  | { readonly page: "settings"; readonly part: SettingsPart }
  | { readonly page: "vault" }
  | { readonly page: "connectors" };

export type LinkEvent =
  | {
      readonly kind: "from";
      readonly from: From;
      readonly event: LinkEvent;
    }
  | { readonly kind: "line"; readonly line: Line }
  | { readonly kind: "ask"; readonly ask: Ask }
  | { readonly kind: "decided"; readonly id: number; readonly ok: boolean }
  | { readonly kind: "lapsed"; readonly id: number }
  | { readonly kind: "ran"; readonly id: number; readonly came: Came | null }
  | {
      readonly kind: "failed";
      readonly failure: Failure;
      readonly detail: string;
      readonly at?: number;
    }
  | { readonly kind: "retried" }
  | { readonly kind: "turn" }
  | { readonly kind: "form"; readonly form: FormAsk }
  | { readonly kind: "job"; readonly job: Job }
  | { readonly kind: "jobNow"; readonly now: JobNow }
  | { readonly kind: "jobStopFailed"; readonly id: string }
  | { readonly kind: "screen"; readonly said: ScreenSaid }
  | { readonly kind: "screenDown" }
  | { readonly kind: "glance"; readonly glance: Glance }
  | {
      readonly kind: "found";
      readonly query: string;
      readonly before: string | null;
      readonly found: Finds;
    }
  | {
      readonly kind: "past";
      readonly id: string;
      readonly toward: Toward;
      readonly run: PastRun;
    }
  | { readonly kind: "routines"; readonly list: RoutineList }
  | { readonly kind: "skills"; readonly list: SkillList }
  | { readonly kind: "siteIcons"; readonly icons: readonly SiteIcon[] }
  | {
      readonly kind: "skill";
      readonly name: string;
      readonly skill: SkillPage | null;
      readonly changed: boolean;
      readonly refused: string | null;
    }
  | { readonly kind: "memory"; readonly list: MemoryList }
  | {
      readonly kind: "fact";
      readonly id: string;
      readonly fact: FactPage | null;
    }
  | { readonly kind: "usage"; readonly usage: UsageReport }
  | { readonly kind: "settings"; readonly page: SettingsPage }
  | { readonly kind: "vault"; readonly list: VaultList }
  | { readonly kind: "connectors"; readonly list: ConnectorList }
  | { readonly kind: "unanswered"; readonly page: AskedPage }
  | { readonly kind: "persona"; readonly persona: Persona }
  | {
      readonly kind: "named";
      readonly channel: string;
      readonly place: string;
      readonly room: Room | null;
    }
  | {
      readonly kind: "formClosed";
      readonly id: number;
      readonly said: string;
    }
  | { readonly kind: "outcome"; readonly outcome: Outcome }
  | {
      readonly kind: "topics";
      readonly list: readonly TopicInfo[];
      readonly defaultUnread: boolean;
      readonly arranges?: boolean;
      readonly instructs?: boolean;
      readonly defaultInstructions?: string;
    }
  | { readonly kind: "topic"; readonly topic: string | null }
  | { readonly kind: "notice"; readonly preview: Preview }
  | { readonly kind: "noticeGone"; readonly tag: string }
  | { readonly kind: "noticesGone" }
  | {
      readonly kind: "pcs";
      readonly pcs: readonly KnownPc[];
      readonly gone: readonly string[];
    }
  | { readonly kind: "again" }
  | { readonly kind: "recalling" }
  | { readonly kind: "recalled" }
  | { readonly kind: "live"; readonly at: number | null }
  | { readonly kind: "working"; readonly busy: boolean }
  | { readonly kind: "taken"; readonly id: string }
  | {
      readonly kind: "kept";
      readonly files: readonly { readonly id: string; readonly path: string }[];
    }
  | {
      readonly kind: "piece";
      readonly path: string;
      readonly at: number;
      readonly size: number;
      readonly modified: number;
      readonly data: string | null;
    }
  | { readonly kind: "closed" };

export type Link = {
  readonly open: (receive: (event: LinkEvent) => void) => () => void;
  readonly say: (
    text: string,
    quote: Quote | null,
    carried: readonly Carried[],
    id: string,
    topic?: string | null,
  ) => boolean;
  readonly decide: (id: number, ok: boolean) => boolean;
  readonly retry: (topic?: string | null) => boolean;
  readonly stopJob: (id: string) => boolean;
  readonly readFile: (path: string, at: number) => boolean;
  readonly answerForm: (
    id: number,
    values: Readonly<Record<string, string>> | null,
  ) => boolean;
  readonly watchScreen: () => boolean;
  readonly nextFrame: () => boolean;
  readonly toScreen: (line: string) => boolean;
  readonly glance: () => boolean;
  readonly find: (query: string, before: string | null) => boolean;
  readonly past: (id: string, toward: Toward) => boolean;
  readonly routines: () => boolean;
  readonly turnRoutine: (id: string, on: boolean) => boolean;
  readonly removeRoutine: (id: string) => boolean;
  readonly skills: () => boolean;
  readonly skill: (name: string) => boolean;
  readonly removeSkill: (name: string, base: string) => boolean;
  readonly changeSkill: (name: string, base: string, body: string) => boolean;
  readonly memory: (query: string) => boolean;
  readonly fact: (id: string) => boolean;
  readonly forgetFact: (id: string) => boolean;
  readonly splitFact: (id: string) => boolean;
  readonly splitAlias: (id: string) => boolean;
  readonly splitGroupName: (id: string) => boolean;
  readonly leaveGroup: (entity: string, group: string) => boolean;
  readonly usage: (span: UsageSpan) => boolean;
  readonly settings: (part: SettingsPart) => boolean;
  readonly setSetting: (
    part: SettingsPart,
    row: string,
    value: string,
    was: string | null,
  ) => boolean;
  readonly vault: () => boolean;
  readonly changeSecret: (
    name: string,
    hosts: readonly string[],
    id: string | null,
    value: string,
  ) => boolean;
  readonly forgetSecret: (name: string) => boolean;
  readonly changeSite: (
    name: string,
    site: string,
    id: string,
    password: string,
    trusted: boolean,
  ) => boolean;
  readonly unlinkSite: (name: string) => boolean;
  readonly connectors: () => boolean;
  readonly addConnector: (input: AddConnectorInput) => boolean;
  readonly changeConnector: (input: ChangeConnectorInput) => boolean;
  readonly connectorLogin: (step: LoginStep) => boolean;
  readonly removeConnector: (name: string) => boolean;
  readonly setScriptConnectorAsk: (name: string, ask: string) => boolean;
  readonly removeScriptConnector: (name: string) => boolean;
  readonly watched: (watched: boolean, topic?: string | null) => boolean;
  readonly notices: (stays: boolean, push: Seat | null) => boolean;
  readonly openTopic: (topic: string | null) => boolean;
  readonly recall: (topic: string | null) => boolean;
  readonly addTopic: (name: string) => boolean;
  readonly removeTopic: (id: string) => boolean;
  readonly instructTopic: (
    id: string | null,
    before: string,
    instructions: string,
  ) => boolean;
  readonly arrangeTopics: (ids: readonly string[]) => boolean;
  readonly close: () => void;
};

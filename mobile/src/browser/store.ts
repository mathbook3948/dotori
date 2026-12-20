import type { Link } from "../link/link";
import {
  allowLine,
  answerLine,
  askLaterLine,
  authLine,
  cardLaterLine,
  giveLine,
  heldAfter,
  letGoLine,
  pickCancelLine,
  pickLine,
  pressLine,
  takeLine,
  type BrowserCard,
  type CardAnswer,
  type FillCard,
  type Mode,
  type OnPage,
  type PageAsk,
  type Picker,
  type Picture,
  type ScreenState,
  type SiteLogin,
} from "./screen";

export const FRAME_EVERY_MS = 500;

const ANSWERED_KEPT = 16;

export type Browser = {
  readonly down: boolean;
  readonly mode: Mode;
  readonly card: BrowserCard | null;
  readonly login: SiteLogin | null;
  readonly asked: PageAsk | null;
  readonly picture: Picture | null;
  readonly url: string | null;
  readonly picker: Picker | null;
};

export type Given = { readonly name: string; readonly secret: string };

export type BrowserStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Browser;
  readonly press: (card: FillCard, at: string, answer: CardAnswer) => void;
  readonly allow: (
    id: number,
    allow: boolean,
    trust: boolean,
    account: number,
  ) => void;
  readonly logIn: (id: number, given: Given | null) => void;
  readonly putOff: () => void;
  readonly hold: (on: boolean) => void;
  readonly input: (lines: readonly string[]) => void;
  readonly pick: (value: number | string) => void;
  readonly pickCancel: () => void;
  readonly answer: (accept: boolean, typed: string | null) => void;
};

const DOWN: Browser = {
  down: true,
  mode: "idle",
  card: null,
  login: null,
  asked: null,
  picture: null,
  url: null,
  picker: null,
};

function kept(answered: readonly number[], id: number): readonly number[] {
  return [...answered, id].slice(-ANSWERED_KEPT);
}

export type AppStates = {
  readonly addEventListener: (
    type: "change",
    listener: (state: string) => void,
  ) => { readonly remove: () => void };
};

export function browserStore(link: Link, appState: AppStates): BrowserStore {
  const listeners = new Set<() => void>();
  let browser = DOWN;
  let state: ScreenState | null = null;
  let answeredCards: readonly number[] = [];
  let answeredLogins: readonly number[] = [];
  let close: (() => void) | null = null;
  let asking = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let holding = false;
  let focused = false;
  let front = true;
  let heard: { readonly remove: () => void } | null = null;
  let taken = false;
  let pressed: OnPage | null = null;

  function change(next: Browser) {
    browser = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function shown(): Browser {
    if (state === null) {
      return { ...DOWN, picture: browser.picture };
    }
    const card = state.card;
    const login = state.login;
    return {
      down: false,
      mode: state.mode,
      card: card !== null && answeredCards.includes(card.id) ? null : card,
      login: login !== null && answeredLogins.includes(login.id) ? null : login,
      asked: state.asked,
      picture: browser.picture,
      url: state.url,
      picker: state.mode === "owner" ? state.picker : null,
    };
  }

  function wantFrame() {
    if (
      asking ||
      timer !== null ||
      !front ||
      (!holding && browser.asked === null)
    ) {
      return;
    }
    asking = link.nextFrame();
  }

  function owning(): boolean {
    return state !== null && state.mode === "owner";
  }

  function takeOver() {
    if (!holding || taken || state === null) {
      return;
    }
    if (state.mode === "owner" || state.mode === "waiting") {
      taken = true;
      return;
    }
    taken = link.toScreen(takeLine());
  }

  function framed(picture: Picture) {
    asking = false;
    change({ ...browser, picture });
    if (holding) {
      wantFrame();
      return;
    }
    if (timer === null) {
      timer = setTimeout(() => {
        timer = null;
        wantFrame();
      }, FRAME_EVERY_MS);
    }
  }

  function stated(next: ScreenState | null) {
    state = next;
    change(shown());
    takeOver();
    wantFrame();
  }

  function letGo() {
    if (pressed !== null && owning()) {
      link.toScreen(letGoLine(pressed));
    }
    pressed = null;
  }

  function settle() {
    const want = focused && front;
    if (want === holding) {
      return;
    }
    holding = want;
    if (want) {
      takeOver();
      wantFrame();
      return;
    }
    letGo();
    if (taken && state !== null && link.toScreen(giveLine(null))) {
      taken = false;
    }
  }

  function watch() {
    asking = false;
    link.watchScreen();
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (close === null) {
        close = link.open((event) => {
          if (event.kind === "again") {
            taken = false;
            stated(null);
            watch();
          } else if (event.kind === "screenDown") {
            asking = false;
            taken = false;
            stated(null);
          } else if (event.kind === "screen") {
            if (event.said.kind === "state") {
              stated(event.said.state);
            } else {
              framed(event.said.picture);
            }
          }
        });
        watch();
        heard = appState.addEventListener("change", (now) => {
          if (now === "background" || now === "active") {
            front = now === "active";
            settle();
          }
        });
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          close?.();
          close = null;
          heard?.remove();
          heard = null;
        }
      };
    },
    snapshot: () => browser,
    press(card, at, answer) {
      if (link.toScreen(pressLine(card, at, answer))) {
        answeredCards = kept(answeredCards, card.id);
        change(shown());
      }
    },
    allow(id, allow, trust, account) {
      if (link.toScreen(allowLine(id, allow, trust, account))) {
        answeredCards = kept(answeredCards, id);
        change(shown());
      }
    },
    logIn(id, given) {
      if (link.toScreen(authLine(id, given))) {
        answeredLogins = kept(answeredLogins, id);
        change(shown());
      }
    },
    putOff() {
      const before = browser;
      const card = shown().card;
      if (card !== null && link.toScreen(cardLaterLine(card.id))) {
        answeredCards = kept(answeredCards, card.id);
      }
      const asked = browser.asked;
      if (
        asked !== null &&
        state !== null &&
        browser.mode !== "owner" &&
        browser.mode !== "waiting" &&
        link.toScreen(askLaterLine(asked.id))
      ) {
        state = { ...state, asked: null };
      }
      const after = shown();
      if (after.card !== before.card || after.asked !== before.asked) {
        change(after);
      }
    },
    hold(on) {
      if (on === focused) {
        return;
      }
      focused = on;
      if (on) {
        settle();
        return;
      }
      letGo();
      holding = false;
      const held = taken;
      taken = false;
      if (state === null) {
        return;
      }
      const ask = state.asked?.id ?? null;
      if (!held && ask === null) {
        return;
      }
      if (link.toScreen(giveLine(ask))) {
        state = { ...state, asked: null, picker: null };
        change(shown());
      }
    },
    input(lines) {
      if (!holding || !owning()) {
        return;
      }
      for (const line of lines) {
        if (link.toScreen(line)) {
          pressed = heldAfter(line, pressed);
        }
      }
    },
    pick(value) {
      picked(pickLine(value));
    },
    pickCancel() {
      picked(pickCancelLine());
    },
    answer(accept, typed) {
      picked(answerLine(accept, typed));
    },
  };

  function picked(line: string) {
    if (state === null || !owning() || !link.toScreen(line)) {
      return;
    }
    state = { ...state, picker: null };
    change(shown());
  }
}

export function asksOwner(browser: Browser): boolean {
  return (
    browser.card !== null || browser.login !== null || browser.asked !== null
  );
}

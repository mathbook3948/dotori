import type { Link } from "../link/link";
import {
  allowLine,
  askLaterLine,
  authLine,
  cardLaterLine,
  pressLine,
  type BrowserCard,
  type CardAnswer,
  type FillCard,
  type Mode,
  type PageAsk,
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
};

export type Given = { readonly name: string; readonly secret: string };

export type BrowserStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Browser;
  readonly press: (card: FillCard, at: string, answer: CardAnswer) => void;
  readonly cardLater: (id: number) => void;
  readonly allow: (
    id: number,
    allow: boolean,
    trust: boolean,
    account: number,
  ) => void;
  readonly logIn: (id: number, given: Given | null) => void;
  readonly askLater: () => void;
};

const DOWN: Browser = {
  down: true,
  mode: "idle",
  card: null,
  login: null,
  asked: null,
  picture: null,
};

function kept(answered: readonly number[], id: number): readonly number[] {
  return [...answered, id].slice(-ANSWERED_KEPT);
}

export function browserStore(link: Link): BrowserStore {
  const listeners = new Set<() => void>();
  let browser = DOWN;
  let state: ScreenState | null = null;
  let answeredCards: readonly number[] = [];
  let answeredLogins: readonly number[] = [];
  let close: (() => void) | null = null;
  let asking = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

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
    };
  }

  function wantFrame() {
    if (asking || timer !== null || browser.asked === null) {
      return;
    }
    asking = link.nextFrame();
  }

  function framed(picture: Picture) {
    asking = false;
    change({ ...browser, picture });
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
    wantFrame();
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
            stated(null);
            watch();
          } else if (event.kind === "screenDown") {
            asking = false;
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
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          close?.();
          close = null;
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
    cardLater(id) {
      if (link.toScreen(cardLaterLine(id))) {
        answeredCards = kept(answeredCards, id);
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
    askLater() {
      const asked = browser.asked;
      if (
        asked === null ||
        browser.mode === "owner" ||
        browser.mode === "waiting" ||
        state === null
      ) {
        return;
      }
      if (link.toScreen(askLaterLine(asked.id))) {
        state = { ...state, asked: null };
        change(shown());
      }
    },
  };
}

export function asksOwner(browser: Browser): boolean {
  return (
    browser.card !== null || browser.login !== null || browser.asked !== null
  );
}

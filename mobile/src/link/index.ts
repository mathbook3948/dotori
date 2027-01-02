import { browserName } from "./browser";
import { webCalls, type PageRust } from "./page";
import { rustPairing } from "./rust";
import { storedDrawer, storedVault, type Kept } from "./stored";
import { oneTab } from "./tab";

declare const dotoriRust: PageRust;
declare const location: { readonly host: string; readonly origin: string };
declare const localStorage: Kept;
declare const navigator: { readonly userAgent: string };
declare const document: {
  readonly hasFocus: () => boolean;
  readonly visibilityState: string;
  addEventListener(kind: "visibilitychange", then: () => void): void;
};
declare const WebSocket: new (address: string) => {
  binaryType: string;
  send(bytes: Uint8Array<ArrayBuffer>): void;
  close(): void;
  addEventListener(kind: "open" | "close", then: () => void): void;
  addEventListener(
    kind: "message",
    then: (said: { readonly data: unknown }) => void,
  ): void;
};
declare function addEventListener(kind: "focus", then: () => void): void;
declare const BroadcastChannel: new (name: string) => {
  addEventListener(kind: "message", then: () => void): void;
  postMessage(said: string): void;
};

const ASK_MS = 8_000;
const BUSY = 503;

const tab = oneTab(
  (then) => {
    const others = new BroadcastChannel("dotori");
    others.addEventListener("message", then);
    return () => others.postMessage("here");
  },
  (then) => {
    addEventListener("focus", then);
    // react-doctor-disable-next-line react-doctor/rn-no-dimensions-get
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") {
        then();
      }
    });
  },
  () => document.hasFocus(),
);

export const sampling: boolean = false;

export const sampledRoute: string | null = null;

export const sampledPlaces: boolean = false;

export const sampledFact: string | null = null;

export const pairing = rustPairing(
  webCalls(dotoriRust, {
    host: location.host,
    dial: (path, ears) => {
      const socket = new WebSocket(
        `${location.origin.replace(/^http/, "ws")}${path}`,
      );
      socket.binaryType = "arraybuffer";
      socket.addEventListener("open", ears.opened);
      socket.addEventListener("message", ({ data }) => ears.heard(data));
      socket.addEventListener("close", ears.closed);
      return socket;
    },
    ask: async (path) => {
      const said = await fetch(path, {
        method: "POST",
        signal: AbortSignal.timeout(ASK_MS),
      });
      if (said.status === BUSY) {
        throw new Error("busy");
      }
      return said.status === 200 ? await said.text() : null;
    },
    tab,
  }),
  storedVault(localStorage),
  storedDrawer(localStorage),
  browserName(navigator.userAgent),
);

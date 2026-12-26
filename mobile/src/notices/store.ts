import type { Link, LinkEvent, Preview, Seat } from "../link/link";

export type Shelf = {
  readonly show: (preview: Preview) => void;
  readonly take: (tag: string) => void;
  readonly takeAll: () => void;
};

export type Removable = { readonly remove: () => void };

export function topicFromTag(tag: string | null): string | null {
  if (tag === null || !tag.startsWith("topic:")) {
    return null;
  }
  const rest = tag.slice("topic:".length);
  const split = rest.indexOf(":");
  if (split <= 0) {
    return null;
  }
  return rest.slice(0, split);
}

export type Phone = {
  readonly shelf: Shelf;
  readonly seat: () => Promise<Seat | null>;
  readonly stays: (front: boolean) => boolean;
  readonly appState: {
    readonly addEventListener: (
      type: "change",
      listener: (state: string) => void,
    ) => Removable;
  };
  readonly tapped: (listener: (tag: string | null) => void) => Removable;
  readonly openChat: (topic: string | null) => void;
  readonly paired: {
    readonly subscribe: (listener: () => void) => () => void;
    readonly snapshot: () => boolean;
  };
  readonly leave: () => void;
};

export type Notices = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => boolean;
  readonly front: (front: boolean) => void;
  readonly onChat: (on: boolean) => void;
};

export function noticesStore(link: Link, phone: Phone): Notices {
  const { shelf, seat, stays } = phone;
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;
  let heard: readonly Removable[] = [];
  let inFront = true;
  let chatOpen = false;
  let watched = false;
  let staying = false;
  let push: Seat | null = null;

  function tellHow() {
    staying = stays(inFront) || inFront;
    link.notices(staying, push);
  }

  function front(now: boolean) {
    inFront = now;
    tellHow();
    look();
  }

  function look() {
    const now = inFront && chatOpen;
    if (now === watched) {
      return;
    }
    watched = now;
    link.watched(now);
    if (now) {
      shelf.takeAll();
    }
    for (const listener of listeners) {
      listener();
    }
  }

  async function greet() {
    link.watched(watched);
    staying = stays(inFront) || inFront;
    push = await seat().catch(() => null);
    tellHow();
  }

  function hear(event: LinkEvent) {
    if (event.kind === "again") {
      void greet();
    } else if (event.kind === "notice") {
      if (staying && !watched) {
        shelf.show(event.preview);
      }
    } else if (event.kind === "noticeGone") {
      shelf.take(event.tag);
    } else if (event.kind === "noticesGone") {
      shelf.takeAll();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (close === null) {
        close = link.open(hear);
        heard = [
          phone.appState.addEventListener("change", (state) => {
            front(state === "active");
          }),
          phone.tapped((tag) => phone.openChat(topicFromTag(tag))),
          {
            remove: phone.paired.subscribe(() => {
              if (!phone.paired.snapshot()) {
                phone.leave();
              }
            }),
          },
        ];
        void greet();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && close !== null) {
          close();
          close = null;
          for (const one of heard) {
            one.remove();
          }
          heard = [];
        }
      };
    },
    snapshot: () => watched,
    front,
    onChat(on) {
      chatOpen = on;
      look();
    },
  };
}

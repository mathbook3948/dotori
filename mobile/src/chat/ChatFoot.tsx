import { useSyncExternalStore } from "react";
import { BrowserAsk } from "../browser/BrowserAsk";
import { asksOwner } from "../browser/store";
import { browser } from "../browser";
import type { Scheme } from "../theme";
import type { Sheet } from "./look";
import { Thinking } from "./Thinking";

export function ChatFoot({
  thinking,
  styles,
  scheme,
}: {
  readonly thinking: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const shown = useSyncExternalStore(browser.subscribe, browser.snapshot);
  const waiting = thinking && !asksOwner(shown);
  return (
    <>
      <BrowserAsk styles={styles} scheme={scheme} />
      <Thinking shown={waiting} styles={styles} />
    </>
  );
}

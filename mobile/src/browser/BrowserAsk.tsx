import { useSyncExternalStore } from "react";
import type { Sheet } from "../chat/look";
import type { Scheme } from "../theme";
import { FillCardView } from "./FillCardView";
import { KeptLogin } from "./KeptLogin";
import { PageCard } from "./PageCard";
import { SiteLogin } from "./SiteLogin";
import { browser } from ".";

export function BrowserAsk({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { card, login, asked, picture } = useSyncExternalStore(
    browser.subscribe,
    browser.snapshot,
  );
  if (card?.kind === "fill") {
    return (
      <FillCardView key={card.id} card={card} styles={styles} scheme={scheme} />
    );
  }
  if (card?.kind === "logIn") {
    return (
      <KeptLogin key={card.id} card={card} styles={styles} scheme={scheme} />
    );
  }
  if (login !== null) {
    return <SiteLogin key={login.id} login={login} styles={styles} />;
  }
  if (asked !== null) {
    return <PageCard asked={asked} picture={picture} styles={styles} />;
  }
  return null;
}

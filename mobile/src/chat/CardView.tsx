import type { Scheme } from "../theme";
import { AskCard } from "./AskCard";
import { FailedCard } from "./FailedCard";
import { FormCard } from "./FormCard";
import { JobCard } from "./JobCard";
import type { Sheet } from "./look";
import type { Card } from "./store";

export function CardView({
  card,
  last,
  styles,
  scheme,
}: {
  readonly card: Card;
  readonly last: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (card.kind === "ask") {
    return <AskCard card={card} styles={styles} scheme={scheme} />;
  }
  if (card.kind === "form") {
    return <FormCard card={card} styles={styles} scheme={scheme} />;
  }
  if (card.kind === "job") {
    return <JobCard card={card} styles={styles} scheme={scheme} />;
  }
  return (
    <FailedCard
      card={card}
      last={last || card.from !== null}
      styles={styles}
      scheme={scheme}
    />
  );
}

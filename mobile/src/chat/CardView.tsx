import type { Scheme } from "../theme";
import { useWide } from "../room";
import { AskCard } from "./AskCard";
import { FailedCard } from "./FailedCard";
import { FormCard } from "./FormCard";
import { JobCard } from "./JobCard";
import type { Sheet } from "./look";
import { PointedCard } from "./Pointed";
import { copied } from "./records";
import { SaidChip } from "./SaidChip";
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
  const wide = useWide();
  if (card.kind === "ask") {
    return wide ? (
      <PointedCard
        text={copied(card.came)}
        at={card.ask.at ?? 0}
        styles={styles}
        scheme={scheme}
      >
        <AskCard card={card} styles={styles} scheme={scheme} />
      </PointedCard>
    ) : (
      <AskCard card={card} styles={styles} scheme={scheme} />
    );
  }
  if (card.kind === "form") {
    return <FormCard card={card} styles={styles} scheme={scheme} />;
  }
  if (card.kind === "settled") {
    return (
      <SaidChip
        said={card.outcome.said}
        under={card.outcome.under}
        connector={card.outcome.connector}
        styles={styles}
        scheme={scheme}
      />
    );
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

import type { Room } from "../link/link";
import type { Scheme } from "../theme";
import { AskCard } from "./AskCard";
import { FailedCard } from "./FailedCard";
import { FormCard } from "./FormCard";
import { JobCard } from "./JobCard";
import type { Sheet } from "./look";
import { roomKey, type Card } from "./store";
import { TrafficLine } from "./TrafficLine";

export function CardView({
  card,
  last,
  rooms,
  styles,
  scheme,
}: {
  readonly card: Card;
  readonly last: boolean;
  readonly rooms: ReadonlyMap<string, Room | null>;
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
  if (card.kind === "traffic") {
    const key = roomKey(card.traffic.channel, card.traffic.place);
    return (
      <TrafficLine
        traffic={card.traffic}
        room={rooms.get(key) ?? null}
        styles={styles}
        scheme={scheme}
      />
    );
  }
  return <FailedCard card={card} last={last} styles={styles} scheme={scheme} />;
}

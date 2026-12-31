import { useRouter } from "expo-router";
import { useState, type ReactNode } from "react";
import { lift } from "../feel";
import { words, type Asked } from "../words";
import { Arrived } from "./Arrived";
import { Confirm } from "./Confirm";
import { EmptyCard } from "./Empty";
import { Page } from "./Page";

type Gone = {
  readonly testID: string;
  readonly said: string;
  readonly now: boolean;
};

type Removing<T> = {
  readonly testID: string;
  readonly label: string;
  readonly ask: Asked;
  readonly run: (item: T) => void;
};

export function ItemPage<T>({
  testID,
  title,
  item,
  gone,
  removing,
  initialAsking = false,
  form = false,
  render,
}: {
  readonly testID: string;
  readonly title: string;
  readonly item: T | null;
  readonly gone: Gone;
  readonly removing: Removing<T>;
  readonly initialAsking?: boolean;
  readonly form?: boolean;
  readonly render: (item: T, flat: boolean, away: boolean) => ReactNode;
}) {
  const [asking, setAsking] = useState(initialAsking);
  const router = useRouter();

  function ask() {
    lift();
    setAsking(true);
  }

  function remove(shown: T) {
    removing.run(shown);
    router.back();
  }

  return (
    <Page
      testID={testID}
      form={form}
      title={title}
      side={
        item === null
          ? null
          : {
              testID: removing.testID,
              label: removing.label,
              icon: "trash-outline",
              onPress: ask,
            }
      }
    >
      {asking && item !== null ? (
        <Confirm
          testID={removing.testID}
          ask={words.asks[removing.ask]}
          onYes={() => remove(item)}
          onClose={() => setAsking(false)}
        />
      ) : null}
      {gone.now ? (
        <EmptyCard testID={gone.testID} said={gone.said} />
      ) : (
        <Arrived
          value={item}
          render={(arrived, away) => render(arrived, asking, away)}
        />
      )}
    </Page>
  );
}

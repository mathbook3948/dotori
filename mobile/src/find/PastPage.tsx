import { useSyncExternalStore } from "react";
import { ChatLine } from "../chat/ChatLine";
import { dayName } from "../chat/days";
import { sheets } from "../chat/look";
import { chat } from "../chat";
import { Arrived } from "../page/Arrived";
import { EmptyCard } from "../page/Empty";
import { useHeadRoom, useListEnd } from "../page/end";
import { Page } from "../page/Page";
import { useScheme } from "../theme";
import { Run, type Sight } from "./Run";
import { arrivedPast, soughtLine, type Opened } from "./store";
import { find } from ".";

const NO_PICTURES: ReadonlyMap<string, string> = new Map();
const SIGHT: Sight = { at: 0.3, under: 0 };

export function PastPage() {
  const { opened } = useSyncExternalStore(find.subscribe, find.snapshot);
  const sought = opened === null ? null : soughtLine(opened);
  const found = opened?.lines.find((said) => said.line.id === sought) ?? null;

  return (
    <Page
      testID="past"
      title={
        found === null || found.line.at <= 0
          ? ""
          : dayName(new Date(found.line.at), new Date())
      }
    >
      <Arrived
        value={arrivedPast(opened)}
        render={(arrived) =>
          arrived.failed !== null ? (
            <EmptyCard testID="past-failed" said={arrived.failed} />
          ) : (
            <Read opened={arrived} />
          )
        }
      />
    </Page>
  );
}

function Read({ opened }: { readonly opened: Opened }) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const end = useListEnd();
  const head = useHeadRoom();
  const { rooms } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  return (
    <Run
      opened={opened}
      sight={SIGHT}
      look="lines"
      lift={head.lift}
      over={head.room}
      under={end}
      styles={styles}
      line={({ line }, day, sought) => (
        <ChatLine
          line={line}
          day={day}
          pictures={NO_PICTURES}
          rooms={rooms}
          flash={sought ? { id: line.id, line: line.id, times: 1 } : null}
          styles={styles}
          scheme={scheme}
          still
        />
      )}
    />
  );
}

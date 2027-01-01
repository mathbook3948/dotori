import { View } from "react-native";
import { ChatLine } from "../chat/ChatLine";
import type { Sheet } from "../chat/look";
import type { Frame, Point } from "../chat/store";
import type { Line, Quote, Room } from "../link/link";
import { spacing, type Scheme } from "../theme";
import { Run } from "./Run";
import { Seeking } from "./seeking";
import type { Opened } from "./store";
import { find } from ".";

export function Stretch({
  opened,
  over,
  under,
  pictures,
  rooms,
  styles,
  scheme,
  onQuote,
  onHold,
}: {
  readonly opened: Opened | null;
  readonly over: number;
  readonly under: number;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
  readonly onHold: (line: Line, frame: Frame, touch: Point) => void;
}) {
  if (opened === null) {
    return null;
  }
  return (
    <View testID="stretch" style={styles.stretch}>
      <Seeking value={opened.query}>
        <Run
          opened={opened}
          sight={{ at: 0, under: over + spacing.turn }}
          look="linesWide"
          over={over + spacing.turn}
          under={under + spacing.xs}
          styles={styles}
          onEnd={find.leave}
          line={({ line }, day) => (
            <ChatLine
              line={line}
              day={day}
              pictures={pictures}
              rooms={rooms}
              flash={null}
              styles={styles}
              scheme={scheme}
              onQuote={onQuote}
              onHold={onHold}
            />
          )}
        />
      </Seeking>
    </View>
  );
}

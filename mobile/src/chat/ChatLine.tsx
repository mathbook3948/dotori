import {
  useRef,
  useSyncExternalStore,
  type ComponentRef,
  type ReactNode,
  type Ref,
} from "react";
import { Text, View, type GestureResponderEvent } from "react-native";
import { GestureDetector } from "react-native-gesture-handler";
import { useLongPressGesture } from "../fingers";
import type { From, Line, Quote, Room, TopicInfo } from "../link/link";
import { headOf, headSaid, type Head } from "./origin";
import { OriginHead, TopicHead } from "./OriginHead";
import { roomKey, type Frame, type Point, type Sought } from "./store";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { lift } from "../feel";
import { persona } from "../persona";
import { words } from "../words";
import Animated from "react-native-reanimated";
import type { Sheet } from "./look";
import { MenuSpot } from "./MenuSpot";
import { moving } from "./motion";
import { actsOn, type Act } from "./acts";
import { Pointed } from "./Pointed";
import { Pulled } from "./Pulled";
import { HOLD_MS, STAY_STILL } from "./pull";
import { SentFiles } from "./SentChip";
import { isOneLine } from "./drawn";
import { quotable } from "./quote";
import { Quoted, Said } from "./Said";
import { chat } from ".";

function unquoted() {}

function unheld() {}

function keepHeld(event: GestureResponderEvent) {
  if (chat.snapshot().held !== null) {
    event.preventDefault();
  }
}

function lineSummary(
  line: Line,
  rooms: ReadonlyMap<string, Room | null>,
  topics: readonly TopicInfo[],
  assistantName: string,
): { readonly head: Head | null; readonly label: string } {
  const { origin } = line;
  const head =
    origin === null
      ? null
      : headOf(
          origin,
          line.speaker,
          rooms.get(roomKey(origin.channel, origin.place)) ?? null,
          words,
          topics,
          assistantName,
        );
  const by =
    line.from !== undefined
      ? line.from.name
      : head !== null
        ? headSaid(head)
        : line.speaker === "owner"
          ? words.me
          : assistantName;
  const what = [line.text, ...line.files.map((file) => file.name)]
    .filter((part) => part !== "")
    .join(", ");
  return { head, label: `${by}, ${what}` };
}

function lapsItsQuote(line: Line, filesUnder: boolean) {
  return (
    line.quote !== null &&
    line.text.trim() !== "" &&
    (filesUnder || line.files.length === 0)
  );
}

function LineContent({
  ref,
  line,
  head,
  from,
  pointed,
  pictures,
  styles,
  scheme,
  onQuote,
}: {
  readonly from: From | null;
  readonly pointed: boolean;
  readonly ref: Ref<ComponentRef<typeof View>>;
  readonly line: Line;
  readonly head: Head | null;
  readonly pictures: ReadonlyMap<string, string>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  const blank = line.text.trim() === "";
  const whole = !blank && line.speaker !== "owner" && !isOneLine(line.blocks);

  const under = useWide() && (line.speaker !== "owner" || line.origin !== null);
  const laps = lapsItsQuote(line, under);
  const files =
    line.files.length === 0 ? null : (
      <SentFiles
        files={line.files}
        speaker={line.speaker}
        pictures={pictures}
        styles={styles}
        scheme={scheme}
      />
    );

  return (
    <View
      onTouchEnd={keepHeld}
      style={[
        line.speaker === "owner" ? styles.ownerSide : styles.assistantSide,
        whole ? styles.assistantWhole : null,
      ]}
    >
      {from === null ? null : (
        <TopicHead from={from} styles={styles} scheme={scheme} />
      )}
      {line.origin === null || head === null ? null : (
        <OriginHead
          origin={line.origin}
          head={head}
          styles={styles}
          scheme={scheme}
        />
      )}
      {line.quote === null ? null : (
        <Quoted
          quote={line.quote}
          laps={laps}
          styles={styles}
          scheme={scheme}
          onQuote={onQuote}
        />
      )}
      {under ? null : files}
      <Bubble
        ref={ref}
        line={line}
        blank={blank}
        whole={whole}
        pointed={pointed}
        laps={laps}
        styles={styles}
      />
      {under ? files : null}
    </View>
  );
}

function Bubble({
  ref,
  line,
  blank,
  whole,
  pointed,
  laps,
  styles,
}: {
  readonly laps: boolean;
  readonly ref: Ref<ComponentRef<typeof View>>;
  readonly line: Line;
  readonly blank: boolean;
  readonly whole: boolean;
  readonly pointed: boolean;
  readonly styles: Sheet;
}) {
  return (
    <View
      ref={ref}
      style={[
        blank
          ? styles.noBubble
          : line.speaker === "owner"
            ? styles.ownerBubble
            : styles.assistantBubble,
        whole ? styles.assistantWhole : null,
        laps ? styles.lapping : null,
        pointed ? styles.lineWords : null,
      ]}
    >
      {blank ? null : <Said line={line} alone={false} styles={styles} />}
    </View>
  );
}

export function ChatLine({
  line,
  styles,
  scheme,
  day,
  pictures,
  rooms,
  flash,
  from = null,
  still = false,
  onQuote = unquoted,
  onHold = unheld,
}: {
  readonly line: Line;
  readonly flash: Sought | null;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly day: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly from?: From | null;
  readonly still?: boolean;
  readonly onQuote?: (quote: Quote) => void;
  readonly onHold?: (line: Line, frame: Frame, touch: Point) => void;
}) {
  const bubble = useRef<ComponentRef<typeof View>>(null);
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const topics = useSyncExternalStore(
    chat.subscribe,
    () => chat.snapshot().topics,
  );
  const { head, label } = lineSummary(line, rooms, topics, look.name);
  const acts = still ? [] : actsOn(line, onQuote);

  const pointed = useWide() && POINTED;

  function held(touch: Point) {
    bubble.current?.measureInWindow((x, y, width, height) => {
      onHold(line, { x, y, width, height }, touch);
    });
  }

  const press = useLongPressGesture({
    runOnJS: true,
    touchAction: "pan-y",
    enabled: !pointed && acts.length > 0,
    minDuration: HOLD_MS,
    maxDistance: STAY_STILL,
    onActivate(event) {
      lift();
      held({ x: event.absoluteX, y: event.absoluteY });
    },
  });

  return (
    <>
      {day === null ? null : (
        <View testID="day" style={styles.day}>
          <Text style={styles.dayText}>{day}</Text>
        </View>
      )}
      <Row
        line={line}
        label={label}
        pointed={pointed}
        acts={acts}
        still={still}
        press={press}
        styles={styles}
        scheme={scheme}
        onMenu={held}
      >
        {flash === null ? null : (
          <Animated.View
            key={flash.id}
            testID="sought"
            pointerEvents="none"
            style={[styles.soughtBand, moving.sought]}
          />
        )}
        <GestureDetector gesture={press}>
          <LineContent
            ref={bubble}
            line={line}
            head={head}
            from={from}
            pointed={pointed}
            pictures={pictures}
            styles={styles}
            scheme={scheme}
            onQuote={onQuote}
          />
        </GestureDetector>
      </Row>
    </>
  );
}

function Row({
  line,
  label,
  pointed,
  acts,
  still,
  press,
  styles,
  scheme,
  onMenu,
  children,
}: {
  readonly line: Line;
  readonly label: string;
  readonly pointed: boolean;
  readonly acts: readonly Act[];
  readonly still: boolean;
  readonly press: ReturnType<typeof useLongPressGesture>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onMenu: (spot: Point) => void;
  readonly children: ReactNode;
}) {
  if (pointed) {
    return (
      <Pointed line={line} label={label} styles={styles} scheme={scheme}>
        <MenuSpot onAsk={acts.length > 0 ? onMenu : null}>{children}</MenuSpot>
      </Pointed>
    );
  }
  return (
    <Pulled
      testID="line"
      shape={line.speaker === "owner" ? "owner" : "assistant"}
      styles={styles}
      icon="arrow-undo-outline"
      color={palettes[scheme].muted}
      heldBy={press}
      onPulled={!still && quotable(line) ? () => chat.reply(line) : null}
      said={{
        label,
        actions: acts.map((act) => ({ name: act.id, label: act.label })),
        onAction: (name) => acts.find((act) => act.id === name)?.act(),
      }}
    >
      {children}
    </Pulled>
  );
}

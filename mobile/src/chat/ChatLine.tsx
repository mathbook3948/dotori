import { Ionicons } from "@expo/vector-icons";
import {
  useRef,
  useSyncExternalStore,
  type ComponentRef,
  type Ref,
} from "react";
import { Image, Pressable, Text, View } from "react-native";
import {
  GestureDetector,
  useLongPressGesture,
} from "react-native-gesture-handler";
import type {
  From,
  Line,
  Quote,
  Room,
  SentFile,
  TopicInfo,
} from "../link/link";
import { headOf, headSaid, type Head } from "./origin";
import { OriginHead, TopicHead } from "./OriginHead";
import { roomKey, type Frame, type Point, type Sought } from "./store";
import { palettes, type Scheme } from "../theme";
import { lift } from "../feel";
import { persona } from "../persona";
import { words } from "../words";
import Animated from "react-native-reanimated";
import { ICON, type Sheet } from "./look";
import { moving } from "./motion";
import { actsOn } from "./acts";
import { Pulled } from "./Pulled";
import { STAY_STILL } from "./pull";
import { seenAmong } from "./pictures";
import { isOneLine } from "./drawn";
import { quotable } from "./quote";
import { isImage, kindOf } from "../attach/names";
import { Quoted, Said } from "./Said";
import { chat } from ".";

const HOLD_MS = 320;

function unquoted() {}

function unheld() {}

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

function LineContent({
  ref,
  line,
  head,
  from,
  pictures,
  styles,
  scheme,
  onQuote,
}: {
  readonly from: From | null;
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

  return (
    <View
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
          styles={styles}
          scheme={scheme}
          onQuote={onQuote}
        />
      )}
      {line.files.length === 0 ? null : (
        <View style={styles.sentFiles}>
          {line.files.map((file) => (
            <SentChip
              key={file.id}
              file={file}
              picture={pictures.get(file.id) ?? null}
              onLook={() => chat.look(seenAmong(line.files, pictures), file.id)}
              styles={styles}
              scheme={scheme}
            />
          ))}
        </View>
      )}
      <View
        ref={ref}
        style={[
          blank
            ? styles.noBubble
            : line.speaker === "owner"
              ? styles.ownerBubble
              : styles.assistantBubble,
          whole ? styles.assistantWhole : null,
        ]}
      >
        {blank ? null : <Said line={line} alone={false} styles={styles} />}
      </View>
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
  const { topics } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const { head, label } = lineSummary(line, rooms, topics, look.name);
  const acts = still ? [] : actsOn(line, onQuote);

  const press = useLongPressGesture({
    runOnJS: true,
    enabled: acts.length > 0,
    minDuration: HOLD_MS,
    maxDistance: STAY_STILL,
    onActivate(event) {
      lift();
      const touch = { x: event.absoluteX, y: event.absoluteY };
      bubble.current?.measureInWindow((x, y, width, height) => {
        onHold(line, { x, y, width, height }, touch);
      });
    },
  });

  return (
    <>
      {day === null ? null : (
        <View testID="day" style={styles.day}>
          <Text style={styles.dayText}>{day}</Text>
        </View>
      )}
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
            pictures={pictures}
            styles={styles}
            scheme={scheme}
            onQuote={onQuote}
          />
        </GestureDetector>
      </Pulled>
    </>
  );
}

function SentChip({
  file,
  picture,
  styles,
  scheme,
  onLook,
}: {
  readonly file: SentFile;
  readonly picture: string | null;
  readonly onLook: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (picture !== null) {
    return (
      <Pressable
        testID="sent-picture"
        accessibilityRole="imagebutton"
        accessibilityLabel={file.name}
        onPress={onLook}
      >
        <Image source={{ uri: picture }} style={styles.sentPicture} />
      </Pressable>
    );
  }
  return (
    <View testID="sent-file" style={styles.sentFile}>
      <Ionicons
        name={isImage(file.name) ? "image-outline" : "document-outline"}
        size={ICON}
        color={palettes[scheme].muted}
      />
      <View style={styles.sentFileSaid}>
        <Text numberOfLines={1} style={styles.sentFileName}>
          {file.name}
        </Text>
        <Text style={styles.sentFileKind}>{kindOf(file.name)}</Text>
      </View>
    </View>
  );
}

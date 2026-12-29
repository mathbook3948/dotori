import { Ionicons } from "@expo/vector-icons";
import { Pressable, Text, View } from "react-native";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { ICON_SMALL, type Sheet } from "./look";
import type { Point } from "./store";

function TopicMark({
  testID,
  active,
  unread,
  slotted,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly active: boolean;
  readonly unread: boolean;
  readonly slotted: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (!active && !unread) {
    return null;
  }
  const palette = palettes[scheme];
  return (
    <View testID={testID} style={slotted ? styles.topicRowMark : undefined}>
      {active ? (
        <Ionicons name="checkmark" size={ICON_SMALL} color={palette.primary} />
      ) : (
        <View style={styles.topicRowDot} />
      )}
    </View>
  );
}

const MOVES = { up: -1, down: 1 };

export function TopicItem({
  testID,
  moreTestID,
  title,
  active,
  unread,
  connected,
  styles,
  scheme,
  onSelect,
  onMore,
  lifted = false,
  up = false,
  down = false,
  onMove,
}: {
  readonly testID: string;
  readonly moreTestID?: string;
  readonly title: string;
  readonly active: boolean;
  readonly unread: boolean;
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSelect: () => void;
  readonly onMore?: ((touch: Point) => void) | undefined;
  readonly lifted?: boolean;
  readonly up?: boolean;
  readonly down?: boolean;
  readonly onMove?: (places: number) => void;
}) {
  const palette = palettes[scheme];
  const showUnread = !active && unread;
  return (
    <View
      style={[
        active ? styles.topicRowActive : styles.topicRow,
        lifted ? styles.topicRowLifted : null,
      ]}
    >
      <Pressable
        testID={testID}
        accessibilityRole="button"
        accessibilityState={{ selected: active }}
        accessibilityActions={[
          ...(up ? [{ name: "up", label: words.moveUp }] : []),
          ...(down ? [{ name: "down", label: words.moveDown }] : []),
        ]}
        onAccessibilityAction={({ nativeEvent: { actionName } }) => {
          if (actionName === "up" || actionName === "down") {
            onMove?.(MOVES[actionName]);
          }
        }}
        onPress={onSelect}
        style={styles.topicRowMain}
      >
        <Text style={styles.topicRowText} numberOfLines={1}>
          {title}
        </Text>
        <TopicMark
          testID={`${testID}-mark`}
          active={active}
          unread={showUnread}
          slotted={onMore === undefined}
          styles={styles}
          scheme={scheme}
        />
      </Pressable>
      {onMore === undefined ? null : (
        <Pressable
          testID={moreTestID}
          accessibilityRole="button"
          accessibilityLabel={words.topicMore}
          disabled={!connected}
          onPress={({ nativeEvent: { pageX, pageY } }) =>
            onMore({ x: pageX, y: pageY })
          }
          style={styles.topicMoreButton}
        >
          <Ionicons
            name="ellipsis-horizontal"
            size={ICON_SMALL}
            color={connected ? palette.muted : palette.line}
          />
        </Pressable>
      )}
    </View>
  );
}

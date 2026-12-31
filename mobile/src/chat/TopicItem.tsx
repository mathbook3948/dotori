import {
  Pressable,
  Text,
  View,
  type GestureResponderEvent,
} from "react-native";
import { useHover } from "../page/hover";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import { palettes, size, spacing, type Scheme } from "../theme";
import { words } from "../words";
import { ICON_SMALL, type Sheet } from "./look";
import type { Point } from "./store";

function TopicMark({
  testID,
  active,
  unread,
  inside,
  alone,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly active: boolean;
  readonly unread: boolean;
  readonly inside: boolean;
  readonly alone: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const wide = useWide();
  if (wide === inside || (!active && !unread)) {
    return null;
  }
  const palette = palettes[scheme];
  return (
    <View
      testID={testID}
      style={wide || alone ? styles.topicRowMark : undefined}
    >
      {active ? (
        <Icon
          name="checkmark"
          size={ICON_SMALL}
          wideSize={ICON_SMALL}
          color={palette.primary}
        />
      ) : (
        <View style={styles.topicRowDot} />
      )}
    </View>
  );
}

function TopicMore({
  testID,
  opened,
  connected,
  styles,
  scheme,
  onMore,
}: {
  readonly testID: string;
  readonly opened: boolean;
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onMore: (touch: Point) => void;
}) {
  const palette = palettes[scheme];
  const wide = useWide();

  function pressed(event: GestureResponderEvent) {
    const { currentTarget, nativeEvent } = event;
    if (wide && typeof currentTarget === "object") {
      currentTarget.measureInWindow((x, y, _width, height) => {
        onMore({ x, y: y + height + spacing.xs });
      });
    } else {
      onMore({ x: nativeEvent.pageX, y: nativeEvent.pageY });
    }
  }

  return (
    <Press
      testID={testID}
      label={words.topicMore}
      disabled={!connected}
      styles={styles}
      look="topicMoreButton"
      over="overRow"
      lit={opened}
      onPress={pressed}
    >
      <Icon
        name="ellipsis-horizontal"
        size={ICON_SMALL}
        wideSize={size["channel-icon"]}
        color={connected ? palette.muted : palette.line}
      />
    </Press>
  );
}

const MOVES = { up: -1, down: 1 };

export function TopicItem({
  testID,
  moreTestID,
  title,
  active,
  unread,
  opened,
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
  readonly moreTestID: string;
  readonly title: string;
  readonly active: boolean;
  readonly unread: boolean;
  readonly opened: boolean;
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
  const wide = useWide();
  const { hovered, enter, leave } = useHover();
  const pointed = wide && (hovered || opened);
  const more = pointed || !(wide && POINTED) ? onMore : undefined;
  return (
    <View
      style={[
        active ? styles.topicRowActive : styles.topicRow,
        pointed ? styles.over : null,
        lifted ? styles.topicRowLifted : null,
      ]}
      onPointerEnter={enter}
      onPointerLeave={leave}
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
          unread={unread}
          inside
          alone={onMore === undefined}
          styles={styles}
          scheme={scheme}
        />
      </Pressable>
      {more === undefined ? null : (
        <TopicMore
          testID={moreTestID}
          opened={opened}
          connected={connected}
          styles={styles}
          scheme={scheme}
          onMore={more}
        />
      )}
      <TopicMark
        testID={`${testID}-mark`}
        active={active}
        unread={unread}
        inside={false}
        alone
        styles={styles}
        scheme={scheme}
      />
    </View>
  );
}

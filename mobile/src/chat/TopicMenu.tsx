import { Text, View, useWindowDimensions } from "react-native";
import Animated from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { tick } from "../feel";
import type { TopicInfo } from "../link/link";
import { Press } from "../page/Press";
import { Away } from "../page/Veil";
import { useWide } from "../room";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { words } from "../words";
import { Glass } from "./Glass";
import { menuPlace, pointerPlace } from "./held";
import { ICON, ICON_SMALL, MENU_ROW, MENU_WIDTH, type Sheet } from "./look";
import { deskMenu } from "./desk";
import { moving } from "./motion";
import type { Point } from "./store";

export type Channel = Pick<TopicInfo, "name" | "instructions"> & {
  readonly id: string | null;
};

export type More = { readonly topic: Channel; readonly at: Point };

type Item = {
  readonly id: string;
  readonly label: string;
  readonly icon: Glyph;
  readonly act: () => void;
};

export function TopicMenu({
  more,
  wide,
  instructs,
  styles,
  scheme,
  onInstruct,
  onRemove,
  onClose,
}: {
  readonly more: More;
  readonly wide: number;
  readonly instructs: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onInstruct: (topic: Channel) => void;
  readonly onRemove: (topic: {
    readonly id: string;
    readonly name: string;
  }) => void;
  readonly onClose: () => void;
}) {
  const screen = useWindowDimensions();
  const { height } = screen;
  const desk = useWide();
  const insets = useSafeAreaInsets();
  const { topic } = more;
  const { id, name } = topic;
  const items: readonly Item[] = [
    ...(instructs
      ? [
          {
            id: "instructions",
            label: words.topicInstructions,
            icon: "pencil-outline" as const,
            act: () => onInstruct(topic),
          },
        ]
      : []),
    ...(id === null
      ? []
      : [
          {
            id: "remove",
            label: words.removeTopic,
            icon: "trash-outline" as const,
            act: () => onRemove({ id, name }),
          },
        ]),
  ];
  const at = desk
    ? pointerPlace(more.at, deskMenu(items.length), screen)
    : menuPlace(
        more.at,
        { width: MENU_WIDTH, height: items.length * MENU_ROW + spacing.sm },
        {
          width: wide,
          band: { top: insets.top, bottom: height - insets.bottom },
        },
      );

  return (
    <View testID="topic-menu" style={styles.overlay}>
      <Away
        testID="topic-menu-away"
        label={words.closeMenu}
        onPress={onClose}
      />
      <Animated.View style={[styles.menuPlace, moving.menu, placed(at)]}>
        <Glass styles={styles} scheme={scheme} shape="menu">
          {items.map((item) => (
            <Press
              key={item.id}
              testID={`topic-menu-${item.id}`}
              role="menuitem"
              onPress={() => {
                tick();
                onClose();
                item.act();
              }}
              styles={styles}
              look="menuItem"
            >
              <Icon
                name={item.icon}
                size={ICON}
                wideSize={ICON_SMALL}
                color={palettes[scheme].muted}
              />
              <Text style={styles.menuText}>{item.label}</Text>
            </Press>
          ))}
        </Glass>
      </Animated.View>
    </View>
  );
}

import { Ionicons } from "@expo/vector-icons";
import type { ComponentRef, RefObject } from "react";
import { Pressable, Text, View, useWindowDimensions } from "react-native";
import Animated from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import type { Quote } from "../link/link";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { ICON, MENU_ROW, MENU_WIDTH, type Sheet } from "./look";
import { moving } from "./motion";
import { actsOn } from "./acts";
import { Glass } from "./Glass";
import { heldPlace } from "./held";
import { Said } from "./Said";
import type { Held } from "./store";
import { Away, Veil } from "../page/Veil";
import { words } from "../words";
import { chat } from ".";

export function LineMenu({
  held,
  styles,
  scheme,
  behind,
  onQuote,
}: {
  readonly held: Held;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onQuote: (quote: Quote) => void;
}) {
  const { line, room } = held;
  const { width, height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const owner = line.speaker === "owner";

  const items = actsOn(line, onQuote);

  const { band, lifts, bubble, menu } = heldPlace(
    held,
    owner ? "owner" : "assistant",
    { width: MENU_WIDTH, height: items.length * MENU_ROW + spacing.sm },
    {
      width,
      band: {
        top: Math.max(room.y, insets.top),
        bottom: Math.min(room.y + room.height, height - insets.bottom),
      },
    },
  );

  const liftedRoom = placed({ top: band.top, height: band.bottom - band.top });
  const lifted = placed({
    left: bubble.left,
    top: bubble.top - band.top,
    width: bubble.width,
  });
  const menuAt = placed(menu);

  return (
    <View testID="line-menu" style={styles.overlay}>
      <Veil behind={behind} />
      <View style={[styles.liftedRoom, liftedRoom]}>
        <Animated.View
          testID="lifted"
          style={[
            styles.lifted,
            owner ? styles.ownerBubble : styles.assistantBubble,
            lifts ? moving.lifted : null,
            lifted,
          ]}
        >
          <Said line={line} alone styles={styles} />
        </Animated.View>
      </View>
      <Away testID="scrim" label={words.closeMenu} onPress={chat.letGo} />
      <Animated.View
        testID="held-menu"
        style={[styles.menuPlace, moving.menu, menuAt]}
      >
        <Glass styles={styles} scheme={scheme} shape="menu">
          {items.map((item) => (
            <Pressable
              key={item.id}
              testID={`menu-${item.id}`}
              accessibilityRole="menuitem"
              onPress={item.act}
              style={styles.menuItem}
            >
              <Ionicons
                name={item.icon}
                size={ICON}
                color={palettes[scheme].muted}
              />
              <Text style={styles.menuText}>{item.label}</Text>
            </Pressable>
          ))}
        </Glass>
      </Animated.View>
    </View>
  );
}

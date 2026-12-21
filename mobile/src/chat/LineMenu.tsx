import { Ionicons } from "@expo/vector-icons";
import { Pressable, Text, View, useWindowDimensions } from "react-native";
import Animated from "react-native-reanimated";
import type { Quote } from "../link/link";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { ICON, MENU_ROW, MENU_WIDTH, moving, type Sheet } from "./look";
import { actsOn } from "./acts";
import { Glass } from "./Glass";
import { Said } from "./Said";
import type { Held } from "./store";
import { chat } from ".";

export function LineMenu({
  held,
  styles,
  scheme,
  onQuote,
}: {
  readonly held: Held;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  const { line, frame } = held;
  const { width, height } = useWindowDimensions();
  const owner = line.speaker === "owner";

  const items = actsOn(line, onQuote);

  const tall = items.length * MENU_ROW + spacing.sm;
  const below = frame.y + frame.height + spacing.md;
  const top =
    below + tall <= height - spacing.xl
      ? below
      : Math.max(spacing.xl, frame.y - spacing.md - tall);
  const left = owner
    ? Math.max(spacing.lg, frame.x + frame.width - MENU_WIDTH)
    : Math.min(frame.x, width - spacing.lg - MENU_WIDTH);

  const lifted = placed({ left: frame.x, top: frame.y, width: frame.width });
  const menuAt = placed({ left, top });

  return (
    <View testID="line-menu" style={styles.overlay}>
      <Animated.View style={[styles.scrim, moving.scrim]}>
        <Pressable testID="scrim" style={styles.overlay} onPress={chat.letGo} />
      </Animated.View>
      <Animated.View
        style={[
          styles.lifted,
          owner ? styles.ownerBubble : styles.assistantBubble,
          moving.lifted,
          lifted,
        ]}
      >
        <Said line={line} styles={styles} />
      </Animated.View>
      <Animated.View style={[styles.menuPlace, moving.menu, menuAt]}>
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

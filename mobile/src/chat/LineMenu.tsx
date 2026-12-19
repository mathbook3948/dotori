import { Ionicons } from "@expo/vector-icons";
import { setStringAsync } from "expo-clipboard";
import { GlassView } from "expo-glass-effect";
import type { ComponentProps } from "react";
import {
  Platform,
  Pressable,
  Share,
  Text,
  View,
  useWindowDimensions,
} from "react-native";
import Animated from "react-native-reanimated";
import type { Quote } from "../link/link";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { done } from "../feel";
import { words } from "../words";
import { GLASS, ICON, MENU_ROW, MENU_WIDTH, moving, type Sheet } from "./look";
import { Words } from "./Said";
import type { Held } from "./store";
import { chat } from ".";

type Icon = ComponentProps<typeof Ionicons>["name"];

const SHARE_ICON: Icon =
  Platform.OS === "android" ? "share-social-outline" : "share-outline";

type Item = {
  readonly id: string;
  readonly label: string;
  readonly icon: Icon;
  readonly act: () => void;
};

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
  const quote = line.quote;
  const owner = line.speaker === "owner";

  const items: readonly Item[] = [
    {
      id: "reply",
      label: words.reply,
      icon: "arrow-undo-outline",
      act: () => chat.reply(line),
    },
    {
      id: "copy",
      label: words.copy,
      icon: "copy-outline",
      act: () => {
        chat.letGo();
        void setStringAsync(line.text).then(done);
      },
    },
    {
      id: "share",
      label: words.share,
      icon: SHARE_ICON,
      act: () => {
        chat.letGo();
        void Share.share({ message: line.text }).catch(() => null);
      },
    },
    ...(quote === null
      ? []
      : [
          {
            id: "quoted",
            label: words.toQuoted,
            icon: "return-up-back-outline" as const,
            act: () => {
              chat.letGo();
              onQuote(quote);
            },
          },
        ]),
  ];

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
        <Words line={line} styles={styles} />
      </Animated.View>
      <Animated.View style={[styles.menuPlace, moving.menu, menuAt]}>
        <GlassView
          glassEffectStyle="regular"
          style={[styles.menu, GLASS ? null : styles.solidMenu]}
        >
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
        </GlassView>
      </Animated.View>
    </View>
  );
}

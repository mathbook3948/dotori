import type { ComponentRef, RefObject } from "react";
import { Text, View, useWindowDimensions } from "react-native";
import Animated from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { Icon } from "../page/Icon";
import type { Quote } from "../link/link";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { ICON, ICON_SMALL, MENU_ROW, MENU_WIDTH, type Sheet } from "./look";
import { deskMenu } from "./desk";
import { moving } from "./motion";
import { actsOn } from "./acts";
import { Glass } from "./Glass";
import { heldPlace, pointerPlace } from "./held";
import { Said } from "./Said";
import type { Held } from "./store";
import { Press } from "../page/Press";
import { Away, Veil } from "../page/Veil";
import { words } from "../words";
import { chat } from ".";

const POINTED_ACTS: ReadonlySet<string> = new Set(["reply", "copy"]);

export function LineMenu({
  held,
  styles,
  scheme,
  behind,
  onQuote,
  onReply,
}: {
  readonly held: Held;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onQuote: (quote: Quote) => void;
  readonly onReply: () => void;
}) {
  const { line, room } = held;
  const { width, height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const owner = line.speaker === "owner";

  const pointed = useWide() && POINTED;
  const all = actsOn(line, onQuote);
  const items = pointed ? all.filter((act) => POINTED_ACTS.has(act.id)) : all;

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
  const menuAt = placed(
    pointed
      ? pointerPlace(held.touch, deskMenu(items.length), { width, height })
      : menu,
  );

  return (
    <View testID="line-menu" style={styles.overlay}>
      {pointed ? null : (
        <>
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
        </>
      )}
      <Away testID="scrim" label={words.closeMenu} onPress={chat.letGo} />
      <Animated.View
        testID="held-menu"
        style={[styles.menuPlace, moving.menu, menuAt]}
      >
        <Glass styles={styles} scheme={scheme} shape="menu">
          {items.map((item) => (
            <Press
              key={item.id}
              testID={`menu-${item.id}`}
              role="menuitem"
              onPress={() => {
                item.act();
                if (pointed && item.id === "reply") {
                  onReply();
                }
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

import { Ionicons } from "@expo/vector-icons";
import { Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { keptTogether } from "../chat/keep";
import { TILE_ICON, TILE_INK, type Sheet } from "./look";
import type { Talk } from "./motion";

export function Exchange({
  ask,
  reply,
  icon,
  styles,
  moving,
  still,
}: {
  readonly ask: string;
  readonly reply: string;
  readonly icon: "alarm-outline" | "globe-outline" | "folder-outline";
  readonly styles: Sheet;
  readonly moving: Talk;
  readonly still: boolean;
}) {
  return (
    <>
      <Animated.View style={[styles.asked, still ? null : moving.asked]}>
        <View style={styles.ask}>
          <Text style={styles.said}>{keptTogether(ask)}</Text>
        </View>
      </Animated.View>
      <View style={styles.answered}>
        <Animated.View
          style={[styles.tile, moving.tile, still ? null : moving.heard]}
        >
          <Ionicons name={icon} size={TILE_ICON} color={TILE_INK} />
        </Animated.View>
        <View style={styles.answer}>
          <Animated.View style={[styles.reply, still ? null : moving.answered]}>
            <Text style={styles.said}>{keptTogether(reply)}</Text>
          </Animated.View>
          {still ? null : (
            <Animated.View style={[styles.thinking, moving.thinking]}>
              <Animated.View style={[styles.dots, moving.breathing]}>
                <View style={styles.dot} />
                <View style={styles.dot} />
                <View style={styles.dot} />
              </Animated.View>
            </Animated.View>
          )}
        </View>
      </View>
    </>
  );
}

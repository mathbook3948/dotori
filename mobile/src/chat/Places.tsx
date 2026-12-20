import { Ionicons } from "@expo/vector-icons";
import { GlassView } from "expo-glass-effect";
import { useRouter } from "expo-router";
import { Modal, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaProvider, SafeAreaView } from "react-native-safe-area-context";
import { tick } from "../feel";
import { MEMORY } from "../memory/where";
import { ROUTINES } from "../routines/where";
import { SKILLS } from "../skills/where";
import { palettes, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { GLASS, ICON, moving, type Sheet } from "./look";

type Glyph = keyof typeof Ionicons.glyphMap;

type Place = {
  readonly id: string;
  readonly icon: Glyph;
  readonly name: string;
  readonly to: string;
};

const PLACES: readonly Place[] = [
  {
    id: "routines",
    icon: "alarm-outline",
    name: words.routines,
    to: ROUTINES,
  },
  {
    id: "memory",
    icon: "document-text-outline",
    name: words.memory,
    to: MEMORY,
  },
  { id: "skills", icon: "book-outline", name: words.skills, to: SKILLS },
];

export function Places({
  styles,
  scheme,
  onClose,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onClose: () => void;
}) {
  const router = useRouter();
  const palette = palettes[scheme];

  function going(to: string) {
    return () => {
      tick();
      onClose();
      router.navigate(to);
    };
  }

  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={onClose}
    >
      <SafeAreaProvider>
        <View testID="places" style={styles.overlay}>
          <Pressable
            testID="places-away"
            accessibilityRole="button"
            accessibilityLabel={words.closeMenu}
            style={styles.overlay}
            onPress={onClose}
          />
          <SafeAreaView
            edges={["top"]}
            style={styles.overlay}
            pointerEvents="box-none"
          >
            <View style={styles.placesSpot} pointerEvents="box-none">
              <Animated.View style={moving.places}>
                <GlassView
                  glassEffectStyle="regular"
                  style={[styles.places, GLASS ? null : styles.solidMenu]}
                >
                  <View style={styles.placesHead}>
                    <Text style={styles.placesName}>{words.assistant}</Text>
                    <Pressable
                      testID="place-settings"
                      accessibilityRole="button"
                      accessibilityLabel={words.settings}
                      onPress={going(SETTINGS)}
                      style={styles.iconButton}
                    >
                      <Ionicons
                        name="settings-outline"
                        size={ICON - 2}
                        color={palette.muted}
                      />
                    </Pressable>
                  </View>
                  {PLACES.map((place) => (
                    <Pressable
                      key={place.id}
                      testID={`place-${place.id}`}
                      accessibilityRole="button"
                      onPress={going(place.to)}
                      style={styles.placeRow}
                    >
                      <Ionicons
                        name={place.icon}
                        size={ICON}
                        color={palette.text}
                      />
                      <Text style={styles.placeText}>{place.name}</Text>
                    </Pressable>
                  ))}
                </GlassView>
              </Animated.View>
            </View>
          </SafeAreaView>
        </View>
      </SafeAreaProvider>
    </Modal>
  );
}

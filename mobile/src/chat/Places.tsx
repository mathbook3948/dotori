import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { useRouter } from "expo-router";
import { Modal, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { MEMORY } from "../memory/where";
import { persona } from "../persona";
import { ROUTINES } from "../routines/where";
import { SKILLS } from "../skills/where";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { ICON, moving, type Sheet } from "./look";
import { Glass } from "./Glass";

type Glyph = keyof typeof Ionicons.glyphMap;

type Place = {
  readonly id: string;
  readonly icon: Glyph;
  readonly name: "routines" | "memory" | "skills";
  readonly to: string;
};

const PLACES: readonly Place[] = [
  {
    id: "routines",
    icon: "alarm-outline",
    name: "routines",
    to: ROUTINES,
  },
  {
    id: "memory",
    icon: "document-text-outline",
    name: "memory",
    to: MEMORY,
  },
  { id: "skills", icon: "book-outline", name: "skills", to: SKILLS },
];

export function Places({
  styles,
  scheme,
  under,
  onClose,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly under: number;
  readonly onClose: () => void;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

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
      <View testID="places" style={styles.overlay}>
        <Pressable
          testID="places-away"
          accessibilityRole="button"
          accessibilityLabel={words.closeMenu}
          style={styles.overlay}
          onPress={onClose}
        />
        <View
          style={[styles.placesSpot, placed({ top: under + spacing.md })]}
          pointerEvents="box-none"
        >
          <Animated.View style={moving.places}>
            <Glass styles={styles} scheme={scheme} shape="places">
              <View style={styles.placesHead}>
                <Text style={styles.placesName}>{look.name}</Text>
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
                  <Text style={styles.placeText}>{words[place.name]}</Text>
                </Pressable>
              ))}
            </Glass>
          </Animated.View>
        </View>
      </View>
    </Modal>
  );
}

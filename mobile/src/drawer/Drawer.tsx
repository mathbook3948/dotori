import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore, type ReactNode } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { useRouter } from "expo-router";
import { keptTogether } from "../chat/keep";
import { tick } from "../feel";
import { ICON_SMALL, moving, type Sheet } from "../chat/look";
import type { Coming, Learned, Skill } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { MEMORY } from "../memory/where";
import { ROUTINES } from "../routines/where";
import { SKILLS } from "../skills/where";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { drawer } from ".";

type Glyph = keyof typeof Ionicons.glyphMap;

export function Drawer({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const { open, glance } = useSyncExternalStore(
    drawer.subscribe,
    drawer.snapshot,
  );
  if (!open) {
    return null;
  }

  function opening(to: string) {
    return () => {
      tick();
      drawer.close();
      router.navigate(to);
    };
  }

  return (
    <View testID="drawer" style={styles.overlay}>
      <Animated.View style={[styles.scrim, moving.scrim]}>
        <Pressable
          testID="drawer-scrim"
          accessibilityRole="button"
          accessibilityLabel={words.closeMenu}
          style={styles.overlay}
          onPress={drawer.close}
        />
      </Animated.View>
      <Animated.View style={[styles.sheet, moving.drawer]}>
        <SafeAreaView edges={["top", "bottom"]} style={styles.sheetBody}>
          <Section
            id="side-routines"
            icon="alarm-outline"
            title={words.sideRoutines}
            empty={words.noRoutines}
            opens={opening(ROUTINES)}
            openLabel={words.openRoutines}
            count={glance?.routines.length ?? null}
            styles={styles}
            scheme={scheme}
          >
            {glance?.routines.map((coming) => (
              <Routine key={coming.id} coming={coming} styles={styles} />
            ))}
          </Section>
          <Section
            id="side-memory"
            opens={opening(MEMORY)}
            openLabel={words.openMemory}
            icon="document-text-outline"
            title={words.sideRemembered}
            empty={words.noMemory}
            count={glance?.facts.length ?? null}
            styles={styles}
            scheme={scheme}
          >
            {glance?.facts.map((learned) => (
              <Fact key={learned.id} learned={learned} styles={styles} />
            ))}
          </Section>
          <Section
            id="side-skills"
            opens={opening(SKILLS)}
            openLabel={words.openSkills}
            icon="book-outline"
            title={words.sideSkills}
            empty={words.noSkills}
            count={glance?.skills.length ?? null}
            styles={styles}
            scheme={scheme}
          >
            {glance?.skills.map((skill) => (
              <SkillName key={skill.id} skill={skill} styles={styles} />
            ))}
          </Section>
          <Pressable
            testID="side-settings"
            accessibilityRole="button"
            onPress={opening(SETTINGS)}
            style={styles.sideFoot}
          >
            <Ionicons
              name="settings-outline"
              size={ICON_SMALL + 4}
              color={palettes[scheme].muted}
            />
            <Text style={styles.sideText}>{words.settings}</Text>
          </Pressable>
        </SafeAreaView>
      </Animated.View>
    </View>
  );
}

function Section({
  id,
  icon,
  title,
  empty,
  count,
  opens,
  openLabel,
  styles,
  scheme,
  children,
}: {
  readonly id: string;
  readonly icon: Glyph;
  readonly title: string;
  readonly empty: string;
  readonly count: number | null;
  readonly opens: (() => void) | null;
  readonly openLabel: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly children: ReactNode;
}) {
  const muted = palettes[scheme].muted;
  return (
    <View testID={id} style={styles.sideSection}>
      {opens === null ? (
        <View style={styles.sideHead}>
          <Ionicons name={icon} size={ICON_SMALL + 2} color={muted} />
          <Text style={styles.sideHeadText}>{title}</Text>
        </View>
      ) : (
        <Pressable
          testID={`${id}-open`}
          accessibilityRole="button"
          accessibilityLabel={openLabel ?? title}
          onPress={opens}
          style={styles.sideHead}
        >
          <Ionicons name={icon} size={ICON_SMALL + 2} color={muted} />
          <Text style={styles.sideHeadOpens}>{title}</Text>
          <Ionicons name="chevron-forward" size={ICON_SMALL} color={muted} />
        </Pressable>
      )}
      {count === 0 ? (
        <Text testID={`${id}-empty`} style={styles.sideQuiet}>
          {empty}
        </Text>
      ) : (
        <View style={styles.sideSection}>{children}</View>
      )}
    </View>
  );
}

function Routine({
  coming,
  styles,
}: {
  readonly coming: Coming;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.sideRow}>
      <View style={styles.sideMain}>
        <Text numberOfLines={2} style={styles.sideText}>
          {keptTogether(coming.name)}
        </Text>
        {coming.day === null ? null : (
          <Text style={styles.sideQuiet}>{coming.day}</Text>
        )}
      </View>
      <View style={styles.sideTime}>
        {coming.before === "" ? null : (
          <Text style={styles.sideQuiet}>{coming.before}</Text>
        )}
        <Text style={styles.sideTimeFace}>{coming.time}</Text>
        {coming.after === "" ? null : (
          <Text style={styles.sideQuiet}>{coming.after}</Text>
        )}
      </View>
    </View>
  );
}

function Fact({
  learned,
  styles,
}: {
  readonly learned: Learned;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.sideMain}>
      <Text numberOfLines={3} style={styles.sideText}>
        {keptTogether(learned.text)}
      </Text>
      {learned.day === null ? null : (
        <Text style={styles.sideQuiet}>{learned.day}</Text>
      )}
    </View>
  );
}

function SkillName({
  skill,
  styles,
}: {
  readonly skill: Skill;
  readonly styles: Sheet;
}) {
  return (
    <Text numberOfLines={1} style={styles.sideText}>
      {skill.name}
    </Text>
  );
}

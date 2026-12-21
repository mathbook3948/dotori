import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON, ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { tick } from "../feel";
import type { Hinted, SkillList, SkillRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { filled, words } from "../words";
import { SKILL } from "./where";
import { skills } from ".";

export function SkillsPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { list } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  return (
    <SafeAreaView
      testID="skills"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.skills} />
      <Arrived
        value={list}
        render={(arrived) => (
          <Listed list={arrived} styles={styles} scheme={scheme} />
        )}
      />
    </SafeAreaView>
  );
}

function Listed({
  list,
  styles,
  scheme,
}: {
  readonly list: SkillList;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (list.skills.length === 0 && list.broken.length === 0) {
    return (
      <View style={styles.pageEmpty}>
        <Ionicons
          name="book-outline"
          size={ICON * 1.6}
          color={palettes[scheme].muted}
        />
        <Text testID="skills-empty" style={styles.pageEmptyTitle}>
          {keptTogether(list.empty.title)}
        </Text>
        <Text style={styles.pageEmptyHint}>
          {keptTogether(list.empty.hint)}
        </Text>
        <Failed failed={list.failed} styles={styles} />
      </View>
    );
  }
  return (
    <View style={styles.pageList}>
      <FlatList
        data={list.skills}
        keyExtractor={(row) => row.id}
        renderItem={({ item }) => (
          <Skill row={item} styles={styles} scheme={scheme} />
        )}
        ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
        style={styles.pageCard}
      />
      <View style={styles.pageFoot}>
        {list.broken.map((broken) => (
          <Broken key={broken.id} broken={broken} styles={styles} />
        ))}
        <Failed failed={list.failed} styles={styles} />
      </View>
    </View>
  );
}

function Broken({
  broken,
  styles,
}: {
  readonly broken: Hinted;
  readonly styles: Sheet;
}) {
  return (
    <View testID="skill-broken" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{broken.title}</Text>
      <Text style={styles.pageWrongHint}>{keptTogether(broken.hint)}</Text>
    </View>
  );
}

function Failed({
  failed,
  styles,
}: {
  readonly failed: string | null;
  readonly styles: Sheet;
}) {
  return failed === null ? null : (
    <View testID="skills-failed" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(failed)}</Text>
    </View>
  );
}

export function filesSaid(count: number): string {
  return count === 1
    ? words.skillFile
    : filled(words.skillFiles, { count: String(count) });
}

function Skill({
  row,
  styles,
  scheme,
}: {
  readonly row: SkillRow;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];

  function opened() {
    tick();
    skills.open(row.name);
    router.navigate(SKILL);
  }

  return (
    <Pressable
      testID={`skill-${row.id}`}
      accessibilityRole="button"
      accessibilityLabel={row.name}
      onPress={opened}
      style={styles.routineRow}
    >
      <SiteMark site={row.site} styles={styles} scheme={scheme} />
      <View style={styles.routineMain}>
        <Text style={styles.routineName}>{keptTogether(row.name)}</Text>
        <Text numberOfLines={2} style={styles.routineUnder}>
          {keptTogether(row.summary)}
        </Text>
        <Text style={styles.routineUnder}>{filesSaid(row.files)}</Text>
      </View>
      <Ionicons
        name="chevron-forward"
        size={ICON_SMALL}
        color={palette.muted}
      />
    </Pressable>
  );
}

export function SiteMark({
  site,
  styles,
  scheme,
}: {
  readonly site: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const letter = site === null ? null : initialOf(site);
  return (
    <View style={styles.routineMark}>
      {letter === null ? (
        <Ionicons
          name="book-outline"
          size={ICON_SMALL + 2}
          color={palettes[scheme].text}
        />
      ) : (
        <Text style={styles.markLetter}>{letter}</Text>
      )}
    </View>
  );
}

function initialOf(site: string): string {
  const [first] = Array.from(site);
  return (first ?? "?").toUpperCase();
}

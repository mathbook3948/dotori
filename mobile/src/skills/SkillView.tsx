import { Ionicons } from "@expo/vector-icons";
import { setStringAsync } from "expo-clipboard";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, ScrollView, Text, View } from "react-native";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { ItemPage } from "../page/ItemPage";
import { useListEnd, useHeadRoom } from "../page/end";
import { Rich } from "../chat/Rich";
import { iconOf } from "../entries/filter";
import { tick } from "../feel";
import type { SkillFile, SkillPage } from "../link/link";
import { palettes, placed, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { SiteMark } from "./SiteMark";
import { skills } from ".";
import { SkillPane } from "./SkillPane";
import { useWide } from "../room";

export function SkillView() {
  return useWide() ? <SkillPane /> : <SmallSkillView />;
}

function SmallSkillView() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { opened } = useSyncExternalStore(skills.subscribe, skills.snapshot);

  return (
    <ItemPage
      testID="skill-page"
      title={opened?.name ?? ""}
      item={opened?.page ?? null}
      gone={{
        testID: "skill-gone",
        said: words.skillGone,
        now: opened?.gone === true,
      }}
      removing={{
        testID: "skill-remove",
        label: words.removeSkill,
        ask: "removeSkill",
        run: skills.remove,
      }}
      render={(page, flat) => (
        <Opened page={page} flat={flat} styles={styles} scheme={scheme} />
      )}
    />
  );
}

function Opened({
  page,
  flat,
  styles,
  scheme,
}: {
  readonly page: SkillPage;
  readonly flat: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const end = useListEnd();
  const { room, lift } = useHeadRoom(!flat);
  const [shown, setShown] = useState<string | null>(null);
  return (
    <FlatList
      data={page.files}
      keyExtractor={(file) => file.id}
      renderItem={({ item }) => (
        <FileRow
          file={item}
          open={shown === item.id}
          onPress={() => setShown(shown === item.id ? null : item.id)}
          styles={styles}
          scheme={scheme}
        />
      )}
      ListHeaderComponent={<Head page={page} styles={styles} scheme={scheme} />}
      style={placed({ marginTop: lift })}
      contentContainerStyle={[
        styles.skillPage,
        placed({ paddingTop: room, paddingBottom: end }),
      ]}
    />
  );
}

function Head({
  page,
  styles,
  scheme,
}: {
  readonly page: SkillPage;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [copied, setCopied] = useState(false);
  const { icons } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  const palette = palettes[scheme];
  const others = page.files.length > 0;

  function copy() {
    tick();
    void setStringAsync(page.text).then(() => setCopied(true));
  }

  return (
    <View style={styles.skillHead}>
      <Text selectable style={styles.skillAbout}>
        {page.description}
      </Text>
      {page.site === null ? null : (
        <View testID="skill-site" style={styles.skillSite}>
          <Text style={styles.skillLabel}>{words.skillSite}</Text>
          <SiteMark
            site={page.site}
            icon={iconOf(icons, page.site)}
            styles={styles}
            scheme={scheme}
          />
          <Text style={styles.skillHost}>{page.site}</Text>
        </View>
      )}
      <View style={styles.skillSection}>
        <View style={styles.skillSectionHead}>
          <Text style={styles.skillTitle}>{words.skillBody}</Text>
          <Pressable
            testID="skill-copy"
            accessibilityRole="button"
            accessibilityLabel={words.copySkill}
            onPress={copy}
            style={styles.copyButton}
          >
            <Ionicons
              name={copied ? "checkmark" : "copy-outline"}
              size={ICON_SMALL + 2}
              color={palette.muted}
            />
          </Pressable>
        </View>
        <View testID="skill-body" style={styles.skillBody}>
          <Rich blocks={page.body} alone styles={styles} />
        </View>
      </View>
      {others ? (
        <View style={styles.filesTop}>
          <Text style={styles.skillTitle}>{words.skillOtherFiles}</Text>
        </View>
      ) : null}
    </View>
  );
}

function FileRow({
  file,
  open,
  onPress,
  styles,
  scheme,
}: {
  readonly file: SkillFile;
  readonly open: boolean;
  readonly onPress: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  function pressed() {
    tick();
    onPress();
  }

  return (
    <View style={file.last ? styles.skillFileLast : styles.skillFile}>
      <Pressable
        testID="skill-file"
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={pressed}
        style={styles.skillFileHead}
      >
        <Text numberOfLines={1} style={styles.skillFilePath}>
          {file.path}
        </Text>
        <Ionicons
          name={open ? "chevron-up" : "chevron-down"}
          size={ICON_SMALL}
          color={palettes[scheme].muted}
        />
      </Pressable>
      {open ? (
        <ScrollView
          horizontal
          showsHorizontalScrollIndicator={false}
          style={styles.outputBox}
          contentContainerStyle={styles.outputPage}
        >
          <Text testID="skill-file-text" selectable style={styles.outputText}>
            {file.text}
          </Text>
        </ScrollView>
      ) : null}
    </View>
  );
}

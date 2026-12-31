import { setStringAsync } from "expo-clipboard";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { ScrollView, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { Rich } from "../chat/Rich";
import { iconOf } from "../entries/filter";
import type { SkillFile, SkillPage } from "../link/link";
import { Arrived } from "../page/Arrived";
import { Confirm } from "../page/Confirm";
import { EmptyCard } from "../page/Empty";
import { Pane, PaneButton, PaneHead, PaneMain, PaneTop } from "../page/Pane";
import { Table, TableLine, TableRow } from "../page/Table";
import { useScheme } from "../theme";
import { words } from "../words";
import { SiteMark } from "./SiteMark";
import { SKILLS } from "./where";
import { skills } from ".";

export function SkillPane() {
  const styles = useSheet();
  const router = useRouter();
  const { opened } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  const [asking, setAsking] = useState(false);
  const page = opened?.page ?? null;

  function back() {
    router.dismissTo(SKILLS);
  }

  return (
    <Pane testID="skill-page">
      <PaneMain>
        <PaneHead>
          <PaneTop title={opened?.name ?? ""} onBack={back}>
            {page === null ? null : (
              <PaneButton
                testID="skill-remove"
                label={words.removeSkill}
                icon="trash-outline"
                onPress={() => setAsking(true)}
              />
            )}
          </PaneTop>
        </PaneHead>
        <ScrollView
          style={styles.paneBody}
          contentContainerStyle={styles.paneInside}
        >
          {opened?.gone === true ? (
            <EmptyCard testID="skill-gone" said={words.skillGone} />
          ) : (
            <Arrived
              value={page}
              render={(arrived) => <Opened page={arrived} />}
            />
          )}
        </ScrollView>
      </PaneMain>
      {asking && page !== null ? (
        <Confirm
          testID="skill-remove"
          ask={{
            title: `${page.name}: ${words.asks.removeSkill.title}`,
            yes: words.asks.removeSkill.yes,
          }}
          onYes={() => {
            skills.remove(page);
            back();
          }}
          onClose={() => setAsking(false)}
        />
      ) : null}
    </Pane>
  );
}

function Opened({ page }: { readonly page: SkillPage }) {
  const styles = useSheet();
  const scheme = useScheme();
  const { icons } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  return (
    <View style={styles.detail}>
      <View style={styles.detailTop}>
        <Text selectable style={styles.detailAbout}>
          {page.description}
        </Text>
        {page.site === null ? null : (
          <View testID="skill-site" style={styles.detailSite}>
            <Text style={styles.detailSiteLabel}>{words.skillSite}</Text>
            <View style={styles.detailSiteName}>
              <SiteMark
                site={page.site}
                icon={iconOf(icons, page.site)}
                styles={styles}
                scheme={scheme}
              />
              <Text numberOfLines={1} style={styles.tableSaid}>
                {page.site}
              </Text>
            </View>
          </View>
        )}
      </View>
      <Body page={page} />
      {page.files.length === 0 ? null : <Files files={page.files} />}
    </View>
  );
}

function Body({ page }: { readonly page: SkillPage }) {
  const styles = useSheet();
  const [copied, setCopied] = useState(false);

  function copy() {
    void setStringAsync(page.text).then(() => setCopied(true));
  }

  return (
    <View style={styles.detailPart}>
      <View style={styles.detailPartHead}>
        <Text style={styles.tableHeadText}>{words.skillBody}</Text>
        <View style={styles.detailTools}>
          <PaneButton
            testID="skill-copy"
            label={words.copySkill}
            icon={copied ? "checkmark" : "copy-outline"}
            onPress={copy}
          />
        </View>
      </View>
      <View testID="skill-body" style={[styles.detailBody, styles.lineWords]}>
        <Rich blocks={page.body} alone styles={styles} />
      </View>
    </View>
  );
}

function Files({ files }: { readonly files: readonly SkillFile[] }) {
  const styles = useSheet();
  const [shown, setShown] = useState<string | null>(null);
  return (
    <Table
      columns={[
        { id: "files", name: words.skillOtherFiles, cell: "tableRest" },
      ]}
      ends={1}
    >
      {files.map((file) => (
        <TableLine key={file.id}>
          <TableRow
            testID="skill-file"
            opens={{
              label: file.path,
              mark: shown === file.id ? "chevron-up" : "chevron-down",
              run: () => setShown(shown === file.id ? null : file.id),
            }}
          >
            <Text
              numberOfLines={1}
              ellipsizeMode="middle"
              style={styles.tablePath}
            >
              {file.path}
            </Text>
          </TableRow>
          {shown === file.id ? (
            <View style={styles.tableFold}>
              <View style={styles.tableFile}>
                <Text
                  testID="skill-file-text"
                  selectable
                  style={styles.tableFileText}
                >
                  {file.text}
                </Text>
              </View>
            </View>
          ) : null}
        </TableLine>
      ))}
    </Table>
  );
}

import { setStringAsync } from "expo-clipboard";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import {
  ScrollView,
  Text,
  TextInput,
  View,
  type TextInputKeyPressEvent,
} from "react-native";
import { useSheet } from "../chat/desk";
import { Rich } from "../chat/Rich";
import { asksToSave } from "../chat/typed";
import { iconOf } from "../entries/filter";
import type { SkillFile, SkillPage } from "../link/link";
import { Arrived } from "../page/Arrived";
import { Confirm } from "../page/Confirm";
import { EmptyCard } from "../page/Empty";
import {
  Pane,
  PaneButton,
  PaneHead,
  PaneMain,
  PaneTop,
  useToChat,
} from "../page/Pane";
import { Table, TableLine, TableRow } from "../page/Table";
import { useScheme } from "../theme";
import { words } from "../words";
import { SiteMark } from "./SiteMark";
import { SKILLS } from "./where";
import type { Edit, Leaving } from "./store";
import { skills } from ".";

export function SkillPane() {
  const styles = useSheet();
  const router = useRouter();
  const { opened } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  const [asking, setAsking] = useState(false);
  const toChat = useToChat();
  const page = opened?.page ?? null;
  const edit = opened?.edit ?? null;
  const leaving = edit?.leaving ?? null;

  function go(to: Leaving) {
    if (to === "list") {
      router.dismissTo(SKILLS);
    } else if (to === "chat") {
      toChat();
    }
  }

  function leave(to: Leaving) {
    if (skills.leave(to)) {
      go(to);
    }
  }

  return (
    <Pane testID="skill-page" onClose={() => leave("chat")}>
      <PaneMain>
        <PaneHead>
          <PaneTop
            title={opened?.name ?? ""}
            onBack={() => leave("list")}
            closes={edit === null}
          >
            {page === null || edit !== null ? null : (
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
              render={(arrived) => <Shown page={arrived} edit={edit} />}
            />
          )}
        </ScrollView>
      </PaneMain>
      {asking && page !== null ? (
        <Confirm
          testID="skill-remove"
          ask={{
            name: page.name,
            title: words.asks.removeSkill.title,
            yes: words.asks.removeSkill.yes,
          }}
          onYes={() => {
            skills.remove(page);
            go("list");
          }}
          onClose={() => setAsking(false)}
        />
      ) : null}
      {leaving === null ? null : (
        <Confirm
          testID="skill-discard"
          ask={words.asks.discardSkill}
          onYes={() => {
            skills.discard();
            go(leaving);
          }}
          onClose={skills.stay}
        />
      )}
    </Pane>
  );
}

function Shown({
  page,
  edit,
}: {
  readonly page: SkillPage;
  readonly edit: Edit | null;
}) {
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
      {edit === null ? <Body page={page} /> : <Editor edit={edit} />}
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
          <PaneButton
            testID="skill-edit"
            label={words.changeSkill}
            icon="pencil-outline"
            onPress={skills.edit}
          />
        </View>
      </View>
      <View testID="skill-body" style={[styles.detailBody, styles.lineWords]}>
        <Rich blocks={page.body} alone styles={styles} />
      </View>
    </View>
  );
}

function pressed(event: TextInputKeyPressEvent) {
  if (asksToSave(event.nativeEvent)) {
    event.preventDefault();
    skills.save();
  }
}

function Editor({ edit }: { readonly edit: Edit }) {
  const styles = useSheet();
  return (
    <View style={styles.detailPart}>
      <View style={styles.detailPartHead}>
        <Text style={styles.tableHeadText}>{words.skillBody}</Text>
        <View style={styles.detailTools}>
          <PaneButton
            testID="skill-save"
            label={words.saveSkill}
            icon="checkmark"
            onPress={skills.save}
          />
          <PaneButton
            testID="skill-leave"
            label={words.leaveSkill}
            icon="close"
            onPress={() => skills.leave("read")}
          />
        </View>
      </View>
      <View
        style={[
          styles.detailEdit,
          edit.refused === null ? null : styles.detailRefused,
        ]}
      >
        <View>
          <Text aria-hidden style={styles.detailGrows}>
            {`${edit.text}\n`}
          </Text>
          <TextInput
            testID="skill-field"
            accessibilityLabel={words.skillBody}
            autoFocus
            multiline
            value={edit.text}
            onChangeText={skills.write}
            onKeyPress={pressed}
            style={styles.detailField}
          />
        </View>
      </View>
      {edit.refused === null ? null : (
        <Text testID="skill-refused" style={styles.detailRefusal}>
          {edit.refused}
        </Text>
      )}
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

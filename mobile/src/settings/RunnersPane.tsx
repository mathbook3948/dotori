import { useRef, useSyncExternalStore, type ComponentRef } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { agents } from "../icons.gen";
import type {
  Runner,
  RunnerForm,
  SettingsOption,
  SettingsPage,
} from "../link/link";
import { Arrived } from "../page/Arrived";
import { FormGroup, FormNotes } from "../page/Form";
import { MARK_ADD } from "../page/formParts";
import { Icon } from "../page/Icon";
import { MarkTile } from "../page/MarkTile";
import { PaneButton, PaneTop } from "../page/Pane";
import { Press } from "../page/Press";
import {
  NamedCell,
  Table,
  TableLine,
  TableRow,
  type Column,
} from "../page/Table";
import { picking } from "../picking";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { RunnerFields } from "./RunnerFields";
import { RunnerNoted } from "./RunnerNoted";
import { SettingsBody, SettingsHead, SettingsPane } from "./SettingsPane";
import { runnersOf } from "./runners";
import { RUNNERS_PART, sayRunner } from "./sayRunner";
import { settings } from ".";

export function RunnersPane() {
  const shown = settings.of(RUNNERS_PART);
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <SettingsPane testID="setting-page" section="sub-sessions">
      <SettingsHead>
        <PaneTop title={words.partSubSessions} closes={false} />
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={page}
          render={(arrived, away) => (
            <FormGroup title={words.runnersTitle} about={words.runnersAbout}>
              <Runners page={arrived} away={away} />
              <FormNotes under={null} wrong={arrived.note} />
            </FormGroup>
          )}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Runners({
  page,
  away,
}: {
  readonly page: SettingsPage;
  readonly away: boolean;
}) {
  const { items, kinds, form } = runnersOf(page);
  const columns: readonly Column[] = [
    { id: "runner", name: words.runnerColumn, cell: "tableMost" },
    { id: "account", name: words.runnerAccount, cell: "tableRest" },
  ];
  return (
    <Table columns={items.length === 0 ? [] : columns} ends={2}>
      {items.map((item) => (
        <Item
          key={item.id}
          item={item}
          form={form?.id === item.id ? form : null}
          away={away}
        />
      ))}
      {form === null || form.id !== "" ? null : (
        <New form={form} kinds={kinds} away={away} />
      )}
      <Add kinds={kinds} away={away} />
    </Table>
  );
}

function Item({
  item,
  form,
  away,
}: {
  readonly item: Runner;
  readonly form: RunnerForm | null;
  readonly away: boolean;
}) {
  const styles = useSheet();
  return (
    <TableLine>
      <TableRow
        testID={`runner-${item.id}`}
        removes={{
          testID: `runner-remove-${item.id}`,
          label: words.runnerRemove,
          name: item.label,
          asked: "removeRunner",
          run: () => sayRunner("remove", item.id),
        }}
        opens={{
          label: item.label,
          mark: form === null ? "chevron-down" : "chevron-up",
          run: () => {
            if (!away) {
              sayRunner(form === null ? "open" : "close", item.id);
            }
          },
        }}
      >
        <NamedCell
          cell="tableMost"
          name={form?.label ?? item.label}
          under={item.model}
        >
          <MarkTile xml={agents[item.kind]} />
        </NamedCell>
        <View style={styles.tableRest}>
          {item.account === "" ? null : (
            <Text numberOfLines={1} style={styles.tableSaid}>
              {item.account}
            </Text>
          )}
          <RunnerNoted testID={`runner-state-${item.id}`} state={item.state} />
        </View>
      </TableRow>
      {form === null ? null : (
        <View testID="runner-form" style={styles.tableFold}>
          <View style={styles.runnerFold}>
            <RunnerFields form={form} away={away} say={sayRunner} />
          </View>
        </View>
      )}
    </TableLine>
  );
}

function New({
  form,
  kinds,
  away,
}: {
  readonly form: RunnerForm;
  readonly kinds: readonly SettingsOption[];
  readonly away: boolean;
}) {
  const styles = useSheet();
  const about = kinds.find((kind) => kind.id === form.kind)?.about ?? "";
  return (
    <TableLine>
      <View style={styles.runnerHead}>
        <MarkTile xml={agents[form.kind]} />
        <View style={styles.tableLines}>
          <Text style={styles.tableName}>{words.runnerNew}</Text>
          <Text style={styles.tableUnder}>{about}</Text>
        </View>
        <PaneButton
          testID="runner-close"
          label={words.close}
          icon="close"
          onPress={() => sayRunner("close", "")}
        />
      </View>
      <View testID="runner-form" style={styles.tableFold}>
        <View style={styles.runnerFold}>
          <RunnerFields form={form} away={away} say={sayRunner} />
        </View>
      </View>
    </TableLine>
  );
}

function Add({
  kinds,
  away,
}: {
  readonly kinds: readonly SettingsOption[];
  readonly away: boolean;
}) {
  const styles = useSheet();
  const box = useRef<ComponentRef<typeof View>>(null);

  function open() {
    const field = box.current?.getBoundingClientRect();
    if (field !== undefined) {
      const { x, y, width, height } = field;
      picking.open(
        {
          id: "runner-kinds",
          options: kinds,
          marks: agents,
          chosen: "",
          field: { x, y, width, height },
        },
        (kind) => sayRunner("open", `new:${kind}`),
      );
    }
  }

  return (
    <TableLine>
      <View ref={box}>
        <Press
          testID="runner-add"
          disabled={away}
          onPress={open}
          styles={styles}
          look="runnerAdd"
        >
          <View style={styles.tableMark}>
            <Icon
              name="add"
              size={MARK_ADD}
              wideSize={MARK_ADD}
              color={palettes[useScheme()].muted}
            />
          </View>
          <Text style={styles.runnerAddText}>{words.runnerAdd}</Text>
        </Press>
      </View>
    </TableLine>
  );
}

import { useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { WideEmpty } from "../entries/WideForm";
import type { Counted, Figure, UsageBar, UsageReport } from "../link/link";
import { Arrived } from "../page/Arrived";
import { FormGroup } from "../page/Form";
import { DESK_CHART } from "../page/formParts";
import { PaneTop } from "../page/Pane";
import { Table, TableLine, TableRow, type Column } from "../page/Table";
import { Picker } from "../picking/Picker";
import {
  SettingsBody,
  SettingsHead,
  SettingsPane,
} from "../settings/SettingsPane";
import { placed } from "../theme";
import { filled, words } from "../words";
import { usage } from ".";

const WHOLE = 1000;

export function UsagePane() {
  const styles = useSheet();
  const { span, report } = useSyncExternalStore(
    usage.subscribe,
    usage.snapshot,
  );
  const spans = report?.spans ?? [];
  return (
    <SettingsPane testID="usage" section="usage">
      <SettingsHead>
        <PaneTop title={words.usage} closes={false}>
          <View style={styles.spanPick}>
            <Picker
              id="usage-span"
              label={words.usageSpan}
              options={spans.map((named) => ({
                id: named.span,
                label: named.label,
              }))}
              chosen={span}
              blank=""
              narrow={false}
              disabled={false}
              onPick={(picked) => {
                const named = spans.find((each) => each.span === picked);
                if (named !== undefined) {
                  usage.choose(named.span);
                }
              }}
            />
          </View>
        </PaneTop>
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={report}
          render={(arrived) => <Counts report={arrived} />}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Counts({ report }: { readonly report: UsageReport }) {
  const styles = useSheet();
  if (report.empty !== null) {
    return <WideEmpty testID="usage-empty" said={report.empty} />;
  }
  return (
    <>
      <View testID="usage-totals" style={[styles.formCard, styles.countCard]}>
        <View style={styles.countTotals}>
          {report.totals.map((figure) => (
            <Total key={figure.id} figure={figure} />
          ))}
        </View>
        <Chart bars={report.bars} />
      </View>
      <CountTable
        testID="usage-models"
        first={words.usageModel}
        heads={report.totals}
        counted={report.models}
      />
      <CountTable
        testID="usage-works"
        first={words.usageWork}
        heads={report.totals}
        counted={report.works}
      />
    </>
  );
}

function Total({ figure }: { readonly figure: Figure }) {
  const styles = useSheet();
  return (
    <View style={styles.countFigure}>
      <Text numberOfLines={1} style={styles.formNote}>
        {figure.label}
      </Text>
      <Text testID="usage-count" numberOfLines={1} style={styles.countValue}>
        {figure.value}
      </Text>
    </View>
  );
}

function Chart({ bars }: { readonly bars: readonly UsageBar[] }) {
  const styles = useSheet();
  return (
    <View style={styles.countChart}>
      <View testID="usage-chart" style={styles.countBars}>
        {bars.map((bar) => (
          <Bar key={bar.id} bar={bar} />
        ))}
      </View>
      <View style={styles.countEnds}>
        <Text style={styles.formNote}>{bars.at(0)?.name ?? ""}</Text>
        <Text style={styles.formNote}>{bars.at(-1)?.name ?? ""}</Text>
      </View>
    </View>
  );
}

function Bar({ bar }: { readonly bar: UsageBar }) {
  const styles = useSheet();
  return (
    <View
      accessibilityLabel={filled(words.usageBar, {
        name: bar.name,
        count: bar.count,
      })}
      style={styles.countSlot}
    >
      {bar.height === 0 ? null : (
        <View
          style={[
            styles.countBar,
            placed({ height: (DESK_CHART * bar.height) / WHOLE }),
          ]}
        />
      )}
    </View>
  );
}

function CountTable({
  testID,
  first,
  heads,
  counted,
}: {
  readonly testID: string;
  readonly first: string;
  readonly heads: readonly Figure[];
  readonly counted: Counted;
}) {
  const styles = useSheet();
  const columns: readonly Column[] = [
    { id: "name", name: first, cell: "tableRest" },
    ...heads.map((figure): Column => ({
      id: figure.id,
      name: figure.label,
      cell: "tableCount",
    })),
  ];
  return (
    <FormGroup title={counted.title}>
      <Table testID={testID} columns={columns} ends={0}>
        {counted.rows.map((row) => (
          <TableLine key={row.id}>
            <TableRow testID="usage-row">
              <Text numberOfLines={1} style={styles.countName}>
                {row.name}
              </Text>
              {row.figures.map((figure) => (
                <View key={figure.id} style={styles.tableCount}>
                  <Text numberOfLines={1} style={styles.tableSaid}>
                    {figure.value}
                  </Text>
                </View>
              ))}
            </TableRow>
          </TableLine>
        ))}
      </Table>
    </FormGroup>
  );
}

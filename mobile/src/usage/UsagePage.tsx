import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { CHART, ICON, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { tick } from "../feel";
import type {
  Counted,
  CountedRow,
  Figure,
  SpanName,
  UsageBar,
  UsageReport,
  UsageSpan,
} from "../link/link";
import { palettes, placed, useScheme, type Scheme } from "../theme";
import { filled, words } from "../words";
import { usage } from ".";

type Group = { readonly id: string; readonly counted: Counted };

export function UsagePage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { span, report } = useSyncExternalStore(
    usage.subscribe,
    usage.snapshot,
  );
  return (
    <SafeAreaView
      testID="usage"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.usage} />
      <Arrived
        value={report}
        render={(arrived) => (
          <Counts
            span={span}
            report={arrived}
            styles={styles}
            scheme={scheme}
          />
        )}
      />
    </SafeAreaView>
  );
}

function Counts({
  span,
  report,
  styles,
  scheme,
}: {
  readonly span: UsageSpan;
  readonly report: UsageReport;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (report.empty !== null) {
    return (
      <View style={styles.screen}>
        <View style={styles.usageSpans}>
          <Spans spans={report.spans} span={span} styles={styles} />
        </View>
        <View style={styles.pageEmpty}>
          <Ionicons
            name="stats-chart-outline"
            size={ICON * 1.6}
            color={palettes[scheme].muted}
          />
          <Text testID="usage-empty" style={styles.pageEmptyTitle}>
            {keptTogether(report.empty)}
          </Text>
        </View>
      </View>
    );
  }
  const groups: readonly Group[] = [
    { id: "models", counted: report.models },
    { id: "works", counted: report.works },
  ];
  return (
    <FlatList
      data={groups}
      keyExtractor={(group) => group.id}
      renderItem={({ item }) => (
        <GroupCard id={item.id} counted={item.counted} styles={styles} />
      )}
      ListHeaderComponent={
        <View style={styles.usagePage}>
          <Spans spans={report.spans} span={span} styles={styles} />
          <Totals report={report} styles={styles} />
        </View>
      }
      contentContainerStyle={styles.pageList}
    />
  );
}

function Spans({
  spans,
  span,
  styles,
}: {
  readonly spans: readonly SpanName[];
  readonly span: UsageSpan;
  readonly styles: Sheet;
}) {
  return (
    <View accessibilityRole="tablist" style={styles.spans}>
      {spans.map((named) => (
        <SpanChip
          key={named.id}
          named={named}
          on={named.span === span}
          styles={styles}
        />
      ))}
    </View>
  );
}

function SpanChip({
  named,
  on,
  styles,
}: {
  readonly named: SpanName;
  readonly on: boolean;
  readonly styles: Sheet;
}) {
  function chose() {
    tick();
    usage.choose(named.span);
  }

  return (
    <Pressable
      testID={`usage-span-${named.span}`}
      accessibilityRole="tab"
      accessibilityState={{ selected: on }}
      onPress={chose}
      style={on ? styles.spanOn : styles.span}
    >
      <Text style={on ? styles.spanTextOn : styles.spanText}>
        {named.label}
      </Text>
    </Pressable>
  );
}

function Totals({
  report,
  styles,
}: {
  readonly report: UsageReport;
  readonly styles: Sheet;
}) {
  const first = report.bars.at(0)?.name ?? "";
  const last = report.bars.at(-1)?.name ?? "";
  return (
    <View testID="usage-totals" style={styles.usageCard}>
      {report.total === "" ? (
        <Figures figures={report.totals} total styles={styles} />
      ) : (
        <Text testID="usage-total" style={styles.usageTotal}>
          {keptTogether(report.total)}
        </Text>
      )}
      <View>
        <View testID="usage-chart" style={styles.chart}>
          {report.bars.map((bar) => (
            <Bar key={bar.id} bar={bar} styles={styles} />
          ))}
        </View>
        <View style={styles.chartEnds}>
          <Text style={styles.figureLabel}>{first}</Text>
          <Text style={styles.figureLabel}>{last}</Text>
        </View>
      </View>
    </View>
  );
}

function Figures({
  figures,
  total,
  styles,
}: {
  readonly figures: readonly Figure[];
  readonly total: boolean;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.figures}>
      {figures.map((figure) => (
        <View key={figure.id} style={styles.figure}>
          <Text style={styles.figureName}>{figure.label}</Text>
          <Text
            testID="usage-count"
            numberOfLines={1}
            adjustsFontSizeToFit
            style={total ? styles.figureValue : styles.countedValue}
          >
            {figure.value}
          </Text>
        </View>
      ))}
    </View>
  );
}

function Bar({
  bar,
  styles,
}: {
  readonly bar: UsageBar;
  readonly styles: Sheet;
}) {
  return (
    <View
      accessibilityLabel={filled(words.usageBar, {
        name: bar.name,
        count: bar.count,
      })}
      style={styles.barSlot}
    >
      {bar.height === 0 ? null : (
        <View
          style={[styles.bar, placed({ height: (CHART * bar.height) / 1000 })]}
        />
      )}
    </View>
  );
}

function GroupCard({
  id,
  counted,
  styles,
}: {
  readonly id: string;
  readonly counted: Counted;
  readonly styles: Sheet;
}) {
  return (
    <View testID={`usage-${id}`} style={styles.usageGroup}>
      <Text style={styles.skillTitle}>{counted.title}</Text>
      <View style={styles.pageCard}>
        {counted.rows.map((row) => (
          <Row key={row.id} row={row} styles={styles} />
        ))}
      </View>
    </View>
  );
}

function Row({
  row,
  styles,
}: {
  readonly row: CountedRow;
  readonly styles: Sheet;
}) {
  if (row.total !== "") {
    return (
      <View>
        {row.first ? null : <View style={styles.pageSeam} />}
        <View testID="usage-row" style={styles.countedLine}>
          <Text style={styles.countedName}>{row.name}</Text>
          <Text
            testID="usage-count"
            numberOfLines={1}
            style={styles.countedTotal}
          >
            {row.total}
          </Text>
        </View>
      </View>
    );
  }
  return (
    <View>
      {row.first ? null : <View style={styles.pageSeam} />}
      <View style={styles.countedRow}>
        <Text numberOfLines={1} style={styles.routineName}>
          {row.name}
        </Text>
        <Figures figures={row.figures} total={false} styles={styles} />
      </View>
    </View>
  );
}

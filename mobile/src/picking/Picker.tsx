import {
  useRef,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject,
} from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { SettingsOption } from "../link/link";
import { FIELD_ICON } from "../page/formParts";
import { Icon } from "../page/Icon";
import { palettes, useScheme } from "../theme";
import { picking } from ".";

type Picks = {
  readonly id: string;
  readonly label: string;
  readonly options: readonly SettingsOption[];
  readonly chosen: string;
  readonly blank: string;
  readonly disabled: boolean;
  readonly onPick: (id: string) => void;
};

type Box = RefObject<ComponentRef<typeof View> | null>;

function open(box: Box, { id, options, chosen, onPick }: Picks) {
  const field = box.current?.getBoundingClientRect();
  if (field !== undefined) {
    const { x, y, width, height } = field;
    picking.open(
      { id, options, chosen, field: { x, y, width, height } },
      onPick,
    );
  }
}

function useOpened(id: string): boolean {
  const now = useSyncExternalStore(picking.subscribe, picking.snapshot);
  return now?.id === id;
}

function Chevron() {
  return (
    <Icon
      name="chevron-down"
      size={FIELD_ICON}
      wideSize={FIELD_ICON}
      color={palettes[useScheme()].muted}
    />
  );
}

export function Picker(picks: Picks & { readonly narrow: boolean }) {
  const styles = useSheet();
  const box = useRef<ComponentRef<typeof View>>(null);
  const opened = useOpened(picks.id);
  const shown = picks.options.find(({ id }) => id === picks.chosen);
  return (
    <View ref={box} style={picks.narrow ? styles.fieldPicker : null}>
      <Pressable
        testID={picks.id}
        accessibilityRole="button"
        accessibilityLabel={picks.label}
        disabled={picks.disabled || picks.options.length === 0}
        onPress={() => open(box, picks)}
        style={[styles.field, opened ? styles.fieldOpen : null]}
      >
        <Text
          numberOfLines={1}
          style={shown === undefined ? styles.fieldTextBlank : styles.fieldText}
        >
          {shown?.label ?? (picks.chosen === "" ? picks.blank : picks.chosen)}
        </Text>
        <Chevron />
      </Pressable>
    </View>
  );
}

export function TypedPicker(
  picks: Picks & {
    readonly longest: number;
    readonly value: string;
    readonly onEnter?: () => void;
    readonly onChange: (value: string) => void;
    readonly onLeave: () => void;
  },
) {
  const styles = useSheet();
  const box = useRef<ComponentRef<typeof View>>(null);
  const opened = useOpened(picks.id);
  return (
    <View ref={box} style={[styles.field, opened ? styles.fieldOpen : null]}>
      <TextInput
        testID={picks.id}
        accessibilityLabel={picks.label}
        value={picks.value}
        onFocus={picks.onEnter}
        onChangeText={picks.onChange}
        onBlur={picks.onLeave}
        onSubmitEditing={picks.onLeave}
        editable={!picks.disabled}
        maxLength={picks.longest}
        placeholder={picks.blank}
        placeholderTextColor={palettes[useScheme()].muted}
        autoCapitalize="none"
        autoCorrect={false}
        style={styles.fieldInput}
      />
      {picks.options.length === 0 ? null : (
        <Pressable
          testID={`${picks.id}-toggle`}
          accessibilityRole="button"
          accessibilityLabel={picks.label}
          disabled={picks.disabled}
          onPress={() => open(box, picks)}
        >
          <Chevron />
        </Pressable>
      )}
    </View>
  );
}

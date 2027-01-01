import { View } from "react-native";
import type { FormAsk } from "../link/link";
import { CardButton } from "./CardButton";
import type { Sheet } from "./look";

export function FormButtons({
  form,
  styles,
  onLater,
  onKeep,
}: {
  readonly form: FormAsk;
  readonly styles: Sheet;
  readonly onLater: () => void;
  readonly onKeep: (() => void) | null;
}) {
  return (
    <View style={styles.askButtons}>
      <CardButton
        testID="form-later"
        label={form.later}
        look="later"
        styles={styles}
        onPress={onLater}
      />
      {onKeep === null ? null : (
        <CardButton
          testID="form-keep"
          label={form.keep}
          look="main"
          styles={styles}
          onPress={onKeep}
        />
      )}
    </View>
  );
}

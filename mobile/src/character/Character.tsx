import { View } from "react-native";
import Animated from "react-native-reanimated";
import { SvgXml } from "react-native-svg";
import { FIRST, shapes } from "../character.gen";
import {
  contrast,
  paints,
  palettes,
  placed,
  shaded,
  type Scheme,
} from "../theme";
import { EYE_CONTRAST, SQUARE, sheet as styles, type moves } from "./look";

function drawn(markup: string, color: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${SQUARE} ${SQUARE}"><g fill="${color}">${markup}</g></svg>`;
}

export function Character({
  side,
  ground,
  scheme,
  moving,
}: {
  readonly side: number;
  readonly ground: string;
  readonly scheme: Scheme;
  readonly moving: ReturnType<typeof moves>;
}) {
  const shape = shapes[FIRST.kind];
  const paint = paints[scheme];
  const body = paint[FIRST.body];
  const eyes =
    contrast(body, ground) >= EYE_CONTRAST ? ground : palettes[scheme].text;
  return (
    <View
      testID="character"
      style={placed({ width: side, height: side })}
      importantForAccessibility="no-hide-descendants"
    >
      <Animated.View style={[styles.piece, moving.tilting]}>
        <SvgXml
          xml={drawn(shape.top, paint[FIRST.top])}
          width={side}
          height={side}
        />
        <View style={styles.piece}>
          <SvgXml
            xml={drawn(`<path d="${shape.body}"/>`, body)}
            width={side}
            height={side}
          />
        </View>
        <View style={styles.piece}>
          <SvgXml
            xml={drawn(shape.mark, shaded(body))}
            width={side}
            height={side}
          />
        </View>
        <Animated.View style={[styles.piece, moving.looking]}>
          <Animated.View style={[styles.piece, moving.blinking]}>
            <SvgXml xml={drawn(shape.eyes, eyes)} width={side} height={side} />
          </Animated.View>
        </Animated.View>
      </Animated.View>
    </View>
  );
}

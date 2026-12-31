import { useId, useSyncExternalStore } from "react";
import { View } from "react-native";
import Animated from "react-native-reanimated";
import { SvgXml } from "react-native-svg";
import { shapes, textures } from "../character.gen";
import { persona } from "../persona";
import type { Look } from "../persona/store";
import {
  contrast,
  paints,
  palettes,
  placed,
  shaded,
  type Scheme,
} from "../theme";
import {
  EYE_CONTRAST,
  SQUARE,
  sheet as styles,
  type moves,
  type still,
} from "./look";

function drawn(markup: string, color: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${SQUARE} ${SQUARE}"><g fill="${color}">${markup.replaceAll("currentColor", color)}</g></svg>`;
}

function textured(id: string, body: string, marks: string): string {
  return `<defs><clipPath id="${id}"><path d="${body}"/></clipPath></defs><g clip-path="url(#${id})">${marks}</g>`;
}

type Standing = {
  readonly side: number;
  readonly ground: string;
  readonly scheme: Scheme;
  readonly moving: ReturnType<typeof moves> | typeof still;
};

export function Character({ side, ground, scheme, moving }: Standing) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  return (
    <Figure
      look={look}
      side={side}
      ground={ground}
      scheme={scheme}
      moving={moving}
    />
  );
}

export function Figure({
  look,
  side,
  ground,
  scheme,
  moving,
}: Standing & { readonly look: Omit<Look, "name"> }) {
  const clip = useId();
  const shape = shapes[look.kind];
  const paint = paints[scheme];
  const body = paint[look.body];
  const lid = (shape.eyeMiddle / SQUARE - 1 / 2) * side;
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
          xml={drawn(shape.top, paint[look.top])}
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
            xml={drawn(
              textured(clip, shape.body, shape.mark + textures[look.texture]),
              shaded(body),
            )}
            width={side}
            height={side}
          />
        </View>
        <Animated.View style={[styles.piece, moving.looking]}>
          <View style={[styles.piece, placed({ top: lid, bottom: -lid })]}>
            <Animated.View style={[styles.piece, moving.blinking]}>
              <View style={[styles.piece, placed({ top: -lid, bottom: lid })]}>
                <SvgXml
                  xml={drawn(shape.eyes, eyes)}
                  width={side}
                  height={side}
                />
              </View>
            </Animated.View>
          </View>
        </Animated.View>
      </Animated.View>
    </View>
  );
}

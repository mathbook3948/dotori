import { useRouter } from "expo-router";
import { useRef, useState, useSyncExternalStore } from "react";
import { welcoming } from "../pc";
import { HOME } from "../pc/code";
import type { Step } from "../pc/store";
import type { Seen } from "./Flying";
import { Greeting } from "./Greeting";
import { Joining } from "./Joining";

const STILL: Seen = {
  from: null,
  at() {},
};

export function Welcome() {
  const step = useSyncExternalStore(welcoming.subscribe, welcoming.snapshot);
  const [from, setFrom] = useState<number | null>(null);
  const face = useRef(0);
  const scrolled = useRef(0);
  const seen: Seen = {
    from,
    at(top) {
      face.current = top + scrolled.current;
    },
  };

  function scroll(by: number) {
    scrolled.current = by;
  }

  function leave(to: Step) {
    setFrom(face.current - scrolled.current);
    scrolled.current = 0;
    welcoming.go(to);
  }

  return step === "greeting" ? (
    <Greeting seen={seen} onScroll={scroll} onStart={() => leave("joining")} />
  ) : (
    <Joining seen={seen} onBack={() => leave("greeting")} />
  );
}

export function Connecting() {
  const router = useRouter();

  function back() {
    if (router.canGoBack()) {
      router.back();
    } else {
      router.dismissTo(HOME);
    }
  }

  return <Joining seen={STILL} onBack={back} />;
}

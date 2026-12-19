/**
 * Spec 120 FR-029: a character's passage. When a player (or the Game
 * Master) replaces a character whose story has ended with a new one, the
 * screen darkens over the old name, and the new character's page lifts out
 * of the dark. It marks a death at the table, so it is quiet: black, one
 * line of text, no flourish, about two seconds in all.
 *
 * `PassageOut` plays on the review once the replacement is written, then
 * calls `onDone` to leave for the character page. `PassageIn` plays on the
 * character page and never takes clicks: the page is usable underneath the
 * moment it starts to lift. With reduced motion there is no fade to black;
 * the new page cross-fades in briefly. Either way the words are announced.
 */
import { useEffect, useState } from "react";
import { cn } from "@/lib/utils";
import {
  PASSAGE_TIMINGS,
  passageMotion,
  type PassageMotion,
} from "./characterPassage";

function useMotion(): PassageMotion {
  const [motion] = useState<PassageMotion>(() =>
    passageMotion(
      typeof window !== "undefined"
        ? window.matchMedia?.bind(window)
        : undefined,
    ),
  );
  return motion;
}

/** True one frame after mount, so a CSS transition has a start to leave. */
function useStarted(): boolean {
  const [started, setStarted] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() =>
      requestAnimationFrame(() => setStarted(true)),
    );
    return () => cancelAnimationFrame(frame);
  }, []);
  return started;
}

const layerClass =
  "fixed inset-0 z-[10000] grid place-items-center px-6 text-center transition-opacity ease-out";

export function PassageOut({
  name,
  onDone,
}: {
  name: string;
  onDone: () => void;
}) {
  const motion = useMotion();
  const started = useStarted();
  const { outMs } = PASSAGE_TIMINGS[motion];
  useEffect(() => {
    const timer = window.setTimeout(onDone, outMs);
    return () => window.clearTimeout(timer);
  }, [onDone, outMs]);
  const words = `${name}'s story has ended.`;
  if (motion === "reduced") {
    return (
      <p
        className="sr-only"
        role="status"
        data-testid="character-passage-out"
        data-motion={motion}
      >
        {words}
      </p>
    );
  }
  return (
    <div
      className={cn(
        layerClass,
        "bg-black",
        started ? "opacity-100" : "opacity-0",
      )}
      style={{ transitionDuration: `${outMs}ms` }}
      data-testid="character-passage-out"
      data-motion={motion}
    >
      <p
        role="status"
        className="max-w-[40ch] font-heading text-xl font-medium tracking-tight text-balance text-white/80 sm:text-2xl"
      >
        {words}
      </p>
    </div>
  );
}

export function PassageIn({
  name,
  onDone,
}: {
  name: string;
  onDone: () => void;
}) {
  const motion = useMotion();
  const { holdMs, inMs } = PASSAGE_TIMINGS[motion];
  const [lifting, setLifting] = useState(false);
  useEffect(() => {
    const lift = window.setTimeout(
      () => setLifting(true),
      Math.max(16, holdMs),
    );
    const done = window.setTimeout(onDone, holdMs + inMs + 50);
    return () => {
      window.clearTimeout(lift);
      window.clearTimeout(done);
    };
  }, [holdMs, inMs, onDone]);
  const words = `${name} joins the table.`;
  return (
    <div
      aria-hidden={lifting ? true : undefined}
      className={cn(
        layerClass,
        "pointer-events-none",
        motion === "full" ? "bg-black" : "bg-background",
        lifting ? "opacity-0" : "opacity-100",
      )}
      style={{ transitionDuration: `${inMs}ms` }}
      data-testid="character-passage-in"
      data-motion={motion}
    >
      <p
        role="status"
        className={cn(
          "max-w-[40ch] font-heading text-xl font-medium tracking-tight text-balance sm:text-2xl",
          motion === "full" ? "text-white/85" : "sr-only",
        )}
      >
        {words}
      </p>
    </div>
  );
}

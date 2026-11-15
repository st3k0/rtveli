import { useEffect, useRef, useState, type ReactNode } from "react";
import { useInView, useReducedMotion } from "motion/react";

// The pages are written out as HTML with everything showing, so they read in full before any
// script runs. Motion is added afterwards, and only to what the visitor hasn't reached yet:
// something already on screen when the page wakes up is never hidden again.

/** True once `ref` should start its entrance; false while it waits below the screen. */
function useEntrance<T extends Element>(margin: `${number}px` = "-80px") {
  const ref = useRef<T>(null);
  const reduce = useReducedMotion();
  const inView = useInView(ref, { once: true, margin: `0px 0px ${margin} 0px` });
  const [waiting, setWaiting] = useState(false);

  useEffect(() => {
    const node = ref.current;
    if (!node || reduce) return;
    if (node.getBoundingClientRect().top > window.innerHeight) setWaiting(true);
  }, [reduce]);

  return { ref, entered: !waiting || inView };
}

/** Fades its content up as it scrolls into view. */
export function Reveal({ children, className = "", delay = 0 }: { children: ReactNode; className?: string; delay?: number }) {
  const { ref, entered } = useEntrance<HTMLDivElement>();
  return (
    <div
      ref={ref}
      className={`transition-[opacity,translate] duration-700 ease-out ${entered ? "" : "translate-y-6 opacity-0"} ${className}`}
      style={{ transitionDelay: entered ? `${delay}ms` : "0ms" }}
    >
      {children}
    </div>
  );
}

/** For a picture whose parts arrive one after another: how many of `count` are showing. */
export function useSequence<T extends Element>(count: number, every = 650) {
  const { ref, entered } = useEntrance<T>("-120px");
  const [played, setPlayed] = useState<number | null>(null);

  useEffect(() => {
    // Already on screen when the page woke up: leave it as it was drawn.
    if (entered && played === null) return;
    if (!entered) {
      setPlayed(0);
      return;
    }
    if (played !== null && played < count) {
      const timer = setTimeout(() => setPlayed(played + 1), every);
      return () => clearTimeout(timer);
    }
  }, [entered, played, count, every]);

  return { ref, showing: played ?? count };
}

/** One part of a sequence: in place from the start, visible once its turn has come. */
export function Step({ show, children, className = "" }: { show: boolean; children: ReactNode; className?: string }) {
  return (
    <div className={`transition-[opacity,translate] duration-500 ease-out ${show ? "" : "translate-y-2 opacity-0"} ${className}`}>
      {children}
    </div>
  );
}

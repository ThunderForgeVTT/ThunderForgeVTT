import { lazy, type ComponentType } from "react";
import { retryImport } from "@/components/ui/lazy-boundary/retryImport";

/**
 * `React.lazy` for a named export: a section body in its own chunk, fetched
 * the first time its section comes near the screen.
 */
export function lazyNamed<
  K extends string,
  M extends Record<K, ComponentType<never>>,
>(load: () => Promise<M>, name: K) {
  // `lazy` asks for `ComponentType<any>`; the element is still checked
  // against the export's own props, which is `M[K]`.
  return lazy(
    retryImport(() =>
      load().then((module) => ({
        default: module[name] as unknown as ComponentType<object>,
      })),
    ),
  ) as unknown as M[K];
}

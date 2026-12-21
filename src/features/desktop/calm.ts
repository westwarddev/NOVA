import { QueryClient } from "@tanstack/react-query";

/** On the desktop nothing is read more often than this (ms): what hangs on the wall is looked
 * at now and then, not watched, and it must cost next to nothing. */
export const CALM = 3000;

/** The queries of a desktop window: the dock's widgets read what they show, only more calmly. */
export function calmQueries(): QueryClient {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
  const defaults = client.defaultQueryOptions.bind(client);
  client.defaultQueryOptions = ((options: Parameters<typeof defaults>[0]) => {
    const full = defaults(options);
    return typeof full.refetchInterval === "number" && full.refetchInterval < CALM ? { ...full, refetchInterval: CALM } : full;
  }) as typeof client.defaultQueryOptions;
  return client;
}

/** The window's name → its display's key (as `key_of_label` in desktop_layer.rs). */
export function displayOfLabel(label: string): string {
  return label.startsWith("desktop-") ? `mon-${label.slice("desktop-".length)}` : "main";
}

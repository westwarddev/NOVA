import type { LibraryGame } from "../api";

/** What every Start design gets: the games for its shelf (already in order) and how loading went. */
export interface DesignProps {
  games: LibraryGame[];
  /** All games found (the shelf may show fewer). */
  total: number;
  /** Those that can start now (not waiting for an update). */
  ready: number;
  status: "pending" | "error" | "success";
  error: unknown;
  retry: () => void;
}

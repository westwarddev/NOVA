import { Component, createRef, type CSSProperties, type ErrorInfo, type ReactNode } from "react";

/** A page that fails again within this time is not helped by loading it once more. */
const AGAIN_MS = 60_000;
/** When this page last failed: kept over a reload, forgotten with its window. */
const FAILED_AT = "nova.page-failed";

interface Props {
  /** For the log. */
  page: string;
  /** The one line shown when loading it again didn't help; without it the page stays empty. */
  text?: string;
  /** Where the line is: at the top, or at the bottom (the dock's window ends there). */
  at?: "top" | "bottom";
  /** Without anyone who could click (a page nobody sees, or one clicks pass through): it loads
   * itself again after this long (ms). */
  retryAfter?: number;
  /** It stays down: the window may have to do something (give the taskbar back, take clicks). */
  onDown?: (line: HTMLElement | null) => void;
  /** Instead of loading the page again when asked for. */
  onRetry?: () => void;
  reload?: () => void;
  children: ReactNode;
}

interface State {
  failed: boolean;
  down: boolean;
}

const LINE: CSSProperties = { position: "fixed", left: "50%", translate: "-50% 0", boxSizing: "border-box", display: "flex", alignItems: "center", gap: 12, maxWidth: "calc(100vw - 24px)", padding: "8px 8px 8px 18px", borderRadius: 999, border: "1px solid rgb(255 255 255 / 0.12)", background: "rgb(14 16 20 / 0.94)", color: "rgb(255 255 255 / 0.86)", font: "500 13px/1.35 'Inter Variable', 'Segoe UI Variable Text', 'Segoe UI', sans-serif", boxShadow: "0 10px 30px rgb(0 0 0 / 0.35)" };
const BUTTON: CSSProperties = { flex: "none", padding: "7px 14px", borderRadius: 999, border: 0, background: "rgb(255 255 255 / 0.14)", color: "#fff", font: "inherit", cursor: "pointer" };

/** Whether this failure is the second in a short time; remembers it. */
function again(now: number): boolean {
  try {
    const last = Number(sessionStorage.getItem(FAILED_AT) ?? Number.NaN);
    sessionStorage.setItem(FAILED_AT, String(now));
    return now - last < AGAIN_MS;
  } catch {
    // Nothing to remember it with: better one line too early than a page loading for ever.
    return true;
  }
}

/**
 * Around a window's whole page: if it fails, the page loads again by itself, which is nearly
 * always the end of it. Fails it again right away, it says so in one calm line instead of
 * staying empty or loading for ever. Plain styles: most of these pages have no Tailwind.
 */
export class PageBoundary extends Component<Props, State> {
  state: State = { failed: false, down: false };
  line = createRef<HTMLDivElement>();
  timer: ReturnType<typeof setTimeout> | undefined;

  static getDerivedStateFromError(): Partial<State> {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[NOVA] The page "${this.props.page}" failed`, error, info.componentStack);
    if (!again(Date.now())) {
      this.reload();
      return;
    }
    this.setState({ down: true }, () => this.props.onDown?.(this.line.current));
    if (this.props.retryAfter) this.timer = setTimeout(this.reload, this.props.retryAfter);
  }

  componentWillUnmount() {
    clearTimeout(this.timer);
  }

  reload = () => (this.props.reload ?? (() => window.location.reload()))();

  render() {
    if (!this.state.failed) return this.props.children;
    if (!this.state.down || !this.props.text) return null;
    return (
      <div ref={this.line} role="alert" style={{ ...LINE, [this.props.at ?? "top"]: 12 }}>
        <span>{this.props.text}</span>
        <button type="button" style={BUTTON} onClick={this.props.onRetry ?? this.reload}>
          Neu laden
        </button>
      </div>
    );
  }
}

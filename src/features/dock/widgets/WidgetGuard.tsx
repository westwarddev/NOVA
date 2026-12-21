import { RotateCw, TriangleAlert } from "lucide-react";
import { Component, type ErrorInfo, type ReactNode } from "react";
import { Btn, CardHead, TileBox } from "./kit";

interface Props {
  name: string;
  /** What is shown in its place: a tile, a card, or nothing (a tile that runs unseen). */
  as: "tile" | "card" | "nothing";
  children: ReactNode;
}

/** Contains a widget that fails: the dock and the desktop go on, and the widget says so itself. */
export class WidgetGuard extends Component<Props, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[NOVA] The widget "${this.props.name}" failed`, error, info.componentStack);
  }

  retry = () => this.setState({ failed: false });

  render() {
    const { name, as, children } = this.props;
    if (!this.state.failed) return children;
    if (as === "nothing") return null;
    if (as === "tile") {
      return (
        <TileBox className="nova-w-broken">
          <button
            type="button"
            aria-label={`${name} neu laden`}
            title={`${name} klemmt gerade. Klick zum Neuladen.`}
            onClick={(event) => {
              // The tile's own click would open its card.
              event.stopPropagation();
              this.retry();
            }}
            onKeyDown={(event) => event.stopPropagation()}
          >
            <RotateCw size="1.3em" strokeWidth={2} aria-hidden />
          </button>
        </TileBox>
      );
    }
    return (
      <div className="nova-w-broken-card" role="alert">
        <CardHead icon={TriangleAlert} title={name} />
        <p>Dieses Widget klemmt gerade.</p>
        <Btn onClick={this.retry}>Neu laden</Btn>
      </div>
    );
  }
}

import { Component, type ReactNode } from "react";

// What a failed part takes with it: its own state. The mod's changes are held by the backend.
const HELD = "Changes you made but did not save are still held by the app: Save at the top keeps them.";
const PAGE = `${HELD} What you had typed or set on this page without putting it into the mod is lost.`;
const PANEL = `${HELD} The ticks in this panel start over; a mod name comes back only if you had packed or exported with it. A pack or export you had started may already have written its file.`;

/** `line`: a strip or a dialog, which gives way to that line; `float` = over the window; `instead` goes with it. */
type Props = { children: ReactNode; panel?: boolean; onReopen?: () => void; line?: string; float?: boolean; instead?: ReactNode };

/** Keeps one failing part from blanking the window, and offers a way back. */
export default class Safe extends Component<Props, { broke: string | null }> {
  state: { broke: string | null } = { broke: null };
  static getDerivedStateFromError(e: unknown) {
    return { broke: String(e) };
  }
  reopen = () => {
    this.props.onReopen?.();
    this.setState({ broke: null });
  };
  render() {
    if (this.state.broke === null) return this.props.children;
    if (this.props.line)
      return (
        <div className={"broken-line" + (this.props.float ? " float" : "")} role="alert" title={this.state.broke}>
          <span>{this.props.line}</span>
          <button className="small-btn" onClick={this.reopen}>
            Reopen
          </button>
          {this.props.instead}
        </div>
      );
    return (
      <div className="broken" role="alert">
        <p>This part stopped working. Your saved changes are safe. Reopen the page.</p>
        <p className="muted small">{this.props.panel ? PANEL : PAGE}</p>
        <button className="primary" onClick={this.reopen}>
          Reopen
        </button>
        <details className="small muted">
          <summary>What went wrong</summary>
          {this.state.broke}
        </details>
      </div>
    );
  }
}

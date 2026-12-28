import { Component, type ErrorInfo, type ReactNode } from "react";

interface Props {
  children: ReactNode;
  fallbackTitle?: string;
}

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false, message: "" };

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, message: error.message || "Unexpected rendering error" };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Dockhand UI boundary caught:", error, info);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="p-6 bg-card border border-danger/40 rounded-lg text-xs space-y-2">
          <h3 className="text-sm font-semibold text-danger">
            {this.props.fallbackTitle ?? "Something went wrong in this panel"}
          </h3>
          <p className="font-mono text-muted break-all">{this.state.message}</p>
          <button
            onClick={() => this.setState({ hasError: false, message: "" })}
            className="px-3 py-1 rounded bg-[#3a3434] hover:bg-[#494242] text-ink"
          >
            Reload panel
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

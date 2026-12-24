import { Component, type ErrorInfo, type ReactNode } from "react";

/** Stands around the whole app: an error while a page is drawn ends here. */
export class ErrorPage extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };

  static getDerivedStateFromError() {
    return { broken: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(error, info.componentStack);
  }

  render() {
    if (!this.state.broken) return this.props.children;
    return (
      <main>
        <h1>Something went wrong</h1>
        <p>Please load the page again. If it happens once more, call the office.</p>
        <button type="button" onClick={() => window.location.assign("/")}>
          Back to the start page
        </button>
      </main>
    );
  }
}

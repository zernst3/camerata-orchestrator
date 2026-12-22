import { Component, type ReactNode } from "react";

type State = { failed: boolean };

// A page that throws while it renders shows this in its place. App keys one around the pages by
// address, so the menu stays and the next page starts clean; main.tsx keeps one around the whole
// app for the menu and the sign in.
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { failed: false };

  static getDerivedStateFromError(): State {
    return { failed: true };
  }

  componentDidCatch(error: unknown) {
    console.error("A page failed to render", error);
  }

  render() {
    if (this.state.failed) {
      return (
        <main>
          <h1>Something went wrong</h1>
          <p>Go to another page, or reload this one to try again.</p>
        </main>
      );
    }
    return this.props.children;
  }
}

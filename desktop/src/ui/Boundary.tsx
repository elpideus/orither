import { Component, type ErrorInfo, type ReactNode } from "react";

import { faultOf } from "../core/fault";
import { call, forgetAnswers } from "../core/link";

interface Props {
  /** What is shown, as the path of a page. With another one it is tried anew. */
  place: string;
  /** What takes its place once it could not be drawn, with a way to try again. */
  instead: (again: () => void) => ReactNode;
  children: ReactNode;
}

interface State {
  place: string;
  failed: boolean;
}

/** Keeps an error in drawing what is inside it from emptying the whole window, and tells Orither's log. */
export class Boundary extends Component<Props, State> {
  state: State = { place: this.props.place, failed: false };

  static getDerivedStateFromError = () => ({ failed: true });

  static getDerivedStateFromProps = ({ place }: Props, state: State) => (place === state.place ? null : { place, failed: false });

  componentDidCatch(error: unknown, { componentStack }: ErrorInfo) {
    // Only the page: what follows it may name a folder or a chat.
    const page = this.props.place.split("/", 1)[0];
    void call("logs", "fault", { page, ...faultOf(error, componentStack, location.origin) }).catch(() => {});
  }

  again = () => {
    forgetAnswers();
    this.setState({ failed: false });
  };

  render() {
    return this.state.failed ? this.props.instead(this.again) : this.props.children;
  }
}

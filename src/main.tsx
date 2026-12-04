import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { LoadingState } from "./components/ui";
import "./App.css";

const Root =
  import.meta.env.DEV &&
  new URLSearchParams(window.location.search).has("components")
    ? lazy(() => import("./dev/ComponentPreview"))
    : App;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Suspense fallback={<LoadingState label="Loading DevDeck…" />}>
      <Root />
    </Suspense>
  </React.StrictMode>,
);

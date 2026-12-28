import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { initializeLanguage } from "./i18n";
import "./index.css";

// Resolve the display language before the first paint, including first run.
void initializeLanguage().then(() => {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
});

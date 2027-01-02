import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "@fontsource-variable/manrope";
import "./styles.css";
import "./themes.css";
import "./skins.css";
import "./motion.css";
import "./gmod.css";
import { applySettings } from "./lib/settings";

applySettings();

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

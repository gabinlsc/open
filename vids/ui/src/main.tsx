import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Crash } from "./components/Crash";
import "./styles.css";

const root = document.getElementById("root");
if (root) createRoot(root).render(<StrictMode><Crash><App /></Crash></StrictMode>);

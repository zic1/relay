import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { AppShell } from "@/app/AppShell";
import "@/styles/globals.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root element missing from index.html");

createRoot(root).render(
  <StrictMode>
    <AppShell />
  </StrictMode>,
);

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ThemeProvider } from "@spacecorps/components/theme";
import { TooltipProvider } from "@spacecorps/components/ui";

import { App } from "./App.tsx";
import "./index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider defaultTheme="system" storageKey="open-runner-theme">
      <TooltipProvider>
        <App />
      </TooltipProvider>
    </ThemeProvider>
  </StrictMode>,
);

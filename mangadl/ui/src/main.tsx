import { QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Router } from "wouter";
import { useHashPath, useHashSearch } from "./app/hashLocation";
import { watchSafeArea } from "./app/insets";
import { queryClient } from "./app/runtime";
import { Shell } from "./app/Shell";
import "./styles/app.css";

if (import.meta.env.VITE_IPC === "fake") (await import("./ipc/fake/seed")).seed();
watchSafeArea();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <Router hook={useHashPath} searchHook={useHashSearch}>
        <Shell />
      </Router>
    </QueryClientProvider>
  </StrictMode>,
);

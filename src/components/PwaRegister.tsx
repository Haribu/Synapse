"use client";

import { useEffect } from "react";

export function PwaRegister() {
  useEffect(() => {
    if (
      typeof window !== "undefined" &&
      "serviceWorker" in navigator &&
      process.env.NODE_ENV === "production"
    ) {
      const hadController = Boolean(navigator.serviceWorker.controller);
      let refreshing = false;

      const handleControllerChange = () => {
        if (!hadController || refreshing) return;
        refreshing = true;
        window.location.reload();
      };

      navigator.serviceWorker.addEventListener("controllerchange", handleControllerChange);

      navigator.serviceWorker
        .register("/sw.js")
        .then((reg) => {
          console.log("Synapse PWA Service Worker registered:", reg.scope);
          reg.update().catch(() => {});
        })
        .catch((err) => {
          console.warn("Synapse Service Worker registration failed:", err);
        });

      return () => {
        navigator.serviceWorker.removeEventListener("controllerchange", handleControllerChange);
      };
    }
  }, []);

  return null;
}

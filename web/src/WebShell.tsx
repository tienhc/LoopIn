import { useEffect, useState } from "react";
import { App } from "../../src/App";
import { useTranslation } from "../../src/i18n";
import { webCopy } from "./webCopy";

export function WebShell() {
  const { language } = useTranslation();
  const [drawerOpen, setDrawerOpen] = useState(false);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.webApp = "true";
    root.dataset.canScreen = String(Boolean(navigator.mediaDevices?.getDisplayMedia));
  }, []);

  useEffect(() => {
    const mql = window.matchMedia("(max-width: 900px)");
    const shell = document.querySelector<HTMLElement>(".app-shell");
    const sidebar = document.querySelector<HTMLElement>(".sidebar");
    if (!shell || !sidebar) return;

    const collapseSidebar = () => {
      if (shell.getAttribute("data-sidebar-collapsed") === "false") {
        const btn = sidebar.querySelector<HTMLButtonElement>(".sidebar-brand-row .icon-button");
        btn?.click();
      }
    };

    if (mql.matches) {
      collapseSidebar();
    }

    const syncState = () => {
      setDrawerOpen(mql.matches && shell.getAttribute("data-sidebar-collapsed") === "false");
    };
    syncState();

    const observer = new MutationObserver(syncState);
    observer.observe(shell, { attributes: true, attributeFilter: ["data-sidebar-collapsed"] });

    const onMqlChange = () => syncState();
    mql.addEventListener("change", onMqlChange);

    const onSidebarClick = (event: MouseEvent) => {
      if (!mql.matches) return;
      const target = event.target as HTMLElement | null;
      if (!target) return;
      if (
        target.closest(".meeting-select")
        || target.closest(".sidebar-new-button")
        || target.closest(".sidebar-footer-actions button:first-child")
      ) {
        collapseSidebar();
      }
    };
    sidebar.addEventListener("click", onSidebarClick);

    return () => {
      observer.disconnect();
      mql.removeEventListener("change", onMqlChange);
      sidebar.removeEventListener("click", onSidebarClick);
    };
  }, []);

  const collapseFromBackdrop = () => {
    const btn = document.querySelector<HTMLButtonElement>(".sidebar .sidebar-brand-row .icon-button");
    btn?.click();
  };

  return (
    <>
      <App />
      {drawerOpen && (
        <button
          type="button"
          className="web-drawer-backdrop no-print"
          aria-label={webCopy[language].closeBackdrop}
          onClick={collapseFromBackdrop}
        />
      )}
    </>
  );
}

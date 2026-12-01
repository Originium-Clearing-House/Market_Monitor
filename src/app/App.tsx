import { useEffect, useState } from "react";
import { TitleBar } from "@/components/TitleBar";
import { CompactView, DetailView, GlassView } from "@/features/Views";
import {
  AlertsPanel,
  BackupPanel,
  CategoriesPanel,
  Onboarding,
  SettingsPanel,
} from "@/features/Panels";
import { useApp } from "@/stores/app";
import { Change } from "@/components/ui";

export default function App() {
  const ready = useApp((s) => s.ready);
  const error = useApp((s) => s.error);
  const onboarding = useApp((s) => s.onboarding);
  const init = useApp((s) => s.init);
  const mode = useApp((s) => s.windowState?.mode ?? "A");
  const opacity = useApp((s) => s.windowState?.backgroundOpacity ?? 0.85);
  const clickThrough = useApp((s) => s.windowState?.clickThrough ?? false);
  const panel = useApp((s) => s.panel);
  const setPanel = useApp((s) => s.setPanel);
  const toast = useApp((s) => s.toast);
  const dismissToast = useApp((s) => s.dismissToast);
  const collector = useApp((s) => s.collector);
  const licenseNotice = useApp((s) => s.boot?.licenseNotice ?? "");
  const theme = useApp((s) => s.settings?.theme ?? "system");
  const watchlist = useApp((s) => s.watchlist);
  const instruments = useApp((s) => s.instruments);
  const selectedId = useApp((s) => s.selectedId);
  const setSelected = useApp((s) => s.setSelected);
  const setMode = useApp((s) => s.setMode);
  const [noticeHidden, setNoticeHidden] = useState(
    () => sessionStorage.getItem("btmm.noticeHidden") === "1"
  );

  useEffect(() => {
    void init();
  }, [init]);

  // Notification state is a snapshot, not a subscription: refresh it when the
  // window regains focus so a switch flipped in Windows Settings is reflected
  // before the next alert fires (T21).
  useEffect(() => {
    const load = () => {
      const state = useApp.getState();
      void state.loadNotificationState();
      void state.loadUnreadAlerts();
    };
    const onVisible = () => {
      if (document.visibilityState === "visible") load();
    };
    window.addEventListener("focus", load);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.removeEventListener("focus", load);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, []);

  useEffect(() => {
    if (panel === "alerts") {
      const state = useApp.getState();
      void state.loadNotificationState();
      void state.loadUnreadAlerts();
    }
  }, [panel]);

  useEffect(() => {
    document.documentElement.dataset.mode = mode;
    document.documentElement.style.setProperty("--glass-alpha", String(opacity));
  }, [mode, opacity]);

  // Theme: system by default; the settings panel can force dark (black & gold)
  // or light (champagne) regardless of the OS preference.
  useEffect(() => {
    if (theme === "dark" || theme === "light") {
      document.documentElement.dataset.theme = theme;
    } else {
      delete document.documentElement.dataset.theme;
    }
  }, [theme]);

  // Keyboard: Ctrl+1/2/3 switches the window mode, ↑/↓ moves the watched
  // instrument, Enter opens the detail view, Esc closes a panel. Never steals a
  // key while the user is typing in a field.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing =
        !!target &&
        (target.tagName === "INPUT" ||
          target.tagName === "SELECT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable);

      if (event.key === "Escape" && panel !== "none" && !typing) {
        setPanel("none");
        return;
      }
      if ((event.ctrlKey || event.metaKey) && ["1", "2", "3"].includes(event.key) && !typing) {
        event.preventDefault();
        void setMode((["A", "D", "B"] as const)[Number(event.key) - 1]);
        return;
      }
      if (typing || panel !== "none" || onboarding) return;

      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const ids = watchlist.length > 0 ? watchlist : instruments.map((i) => i.instrumentId);
        if (ids.length === 0) return;
        event.preventDefault();
        const current = selectedId ?? ids[0];
        const index = Math.max(0, ids.indexOf(current));
        const next =
          event.key === "ArrowDown"
            ? Math.min(ids.length - 1, index + 1)
            : Math.max(0, index - 1);
        setSelected(ids[next]);
        return;
      }
      if (event.key === "Enter" && mode !== "B" && selectedId) {
        event.preventDefault();
        void setMode("B");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    mode,
    panel,
    onboarding,
    selectedId,
    watchlist,
    instruments,
    setMode,
    setSelected,
    setPanel,
  ]);

  if (!ready) {
    return (
      <div className="boot">
        <div className="boot__mark">BT</div>
        <span>正在初始化行情引擎…</span>
      </div>
    );
  }

  if (error) {
    return (
      <div className="boot">
        <div className="boot__mark boot__mark--error">!</div>
        <span>后端初始化失败，可重试一次</span>
        <code className="boot__error">{error}</code>
        <button type="button" className="ghost-button" onClick={() => void init()}>
          重试
        </button>
      </div>
    );
  }

  if (onboarding) {
    return <Onboarding />;
  }

  return (
    <div className="shell" data-mode={mode} data-panel={panel !== "none"}>
      <TitleBar />

      <main className="shell__content">
        {mode === "A" && <CompactView />}
        {mode === "D" && <GlassView />}
        {mode === "B" && <DetailView />}
      </main>

      {collector?.ok === false && (
        <footer className="shell__notice" data-tone="error">
          采集异常：{collector.error ?? "未知错误"}（最后尝试{" "}
          {new Date(collector.atMs).toLocaleTimeString()}）
        </footer>
      )}

      {!noticeHidden && licenseNotice && (
        <footer className="shell__notice" data-tone="warn">
          <span>{licenseNotice}</span>
          <button
            type="button"
            className="notice__close"
            onClick={() => {
              sessionStorage.setItem("btmm.noticeHidden", "1");
              setNoticeHidden(true);
            }}
            aria-label="隐藏说明"
          >
            ×
          </button>
        </footer>
      )}

      {clickThrough && (
        <footer className="shell__notice" data-tone="info">
          鼠标穿透已开启 — 按 Ctrl+Shift+P 关闭
        </footer>
      )}

      {panel !== "none" && (
        <div className="panel-layer" role="dialog" aria-modal="false">
          <div className="panel-layer__scrim" onClick={() => setPanel("none")} />
          <div className="panel-layer__card">
            {panel === "settings" && <SettingsPanel />}
            {panel === "alerts" && <AlertsPanel />}
            {panel === "backup" && <BackupPanel />}
            {panel === "categories" && <CategoriesPanel />}
            {panel === "diagnostics" && <SettingsPanel />}
          </div>
        </div>
      )}

      {toast && (
        <div className="toast" data-tone={toast.tone} role="status" onClick={dismissToast}>
          {toast.text}
        </div>
      )}
    </div>
  );
}

/** Small helper kept for the compact header experiment; not rendered directly. */
export function MiniChange({ value }: { value: string | null }) {
  return <Change value={value} suffix="%" />;
}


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
  const [noticeHidden, setNoticeHidden] = useState(
    () => sessionStorage.getItem("btmm.noticeHidden") === "1"
  );

  useEffect(() => {
    void init();
  }, [init]);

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
        <span>后端初始化失败</span>
        <code className="boot__error">{error}</code>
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


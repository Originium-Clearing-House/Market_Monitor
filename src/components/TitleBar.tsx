import { getCurrentWindow } from "@tauri-apps/api/window";
import type { WindowMode } from "@/types";
import { MODE_LABEL } from "@/types";
import { useApp } from "@/stores/app";

const MODES: WindowMode[] = ["A", "D", "B"];

export function TitleBar() {
  const windowState = useApp((s) => s.windowState);
  const setMode = useApp((s) => s.setMode);
  const togglePin = useApp((s) => s.togglePin);
  const toggleClickThrough = useApp((s) => s.toggleClickThrough);
  const setPanel = useApp((s) => s.setPanel);
  const panel = useApp((s) => s.panel);
  const refreshing = useApp((s) => s.refreshing);
  const refreshQuotes = useApp((s) => s.refreshQuotes);

  const mode = windowState?.mode ?? "A";
  const pinned = windowState?.alwaysOnTop ?? true;
  const clickThrough = windowState?.clickThrough ?? false;

  const close = () => {
    void getCurrentWindow().close();
  };

  return (
    <header className="titlebar" data-mode={mode}>
      <div className="titlebar__drag" data-tauri-drag-region>
        <span className="titlebar__brand" data-tauri-drag-region>
          <span className="titlebar__mark">BT</span>
          <span className="titlebar__name" data-tauri-drag-region>
            行情监控
          </span>
        </span>
      </div>

      <div className="titlebar__actions">
        <button
          type="button"
          className="icon-button"
          title="立即刷新"
          aria-label="立即刷新"
          data-spin={refreshing}
          onClick={() => void refreshQuotes()}
        >
          ↻
        </button>
        <button
          type="button"
          className="icon-button"
          title="预警"
          aria-label="预警"
          data-active={panel === "alerts"}
          onClick={() => setPanel(panel === "alerts" ? "none" : "alerts")}
        >
          ⚑
        </button>
        <button
          type="button"
          className="icon-button"
          title="设置"
          aria-label="设置"
          data-active={panel === "settings"}
          onClick={() => setPanel(panel === "settings" ? "none" : "settings")}
        >
          ⚙
        </button>

        <div className="mode-switch" role="group" aria-label="窗口形态">
          {MODES.map((value) => (
            <button
              key={value}
              type="button"
              className="mode-switch__button"
              data-active={value === mode}
              onClick={() => void setMode(value)}
              aria-pressed={value === mode}
              title={`${value} · ${MODE_LABEL[value]}`}
            >
              {value}
            </button>
          ))}
        </div>

        {mode !== "A" && (
          <>
            <button
              type="button"
              className="icon-button"
              data-active={pinned}
              onClick={() => void togglePin()}
              aria-pressed={pinned}
              title={pinned ? "取消置顶" : "置顶"}
            >
              钉
            </button>
            <button
              type="button"
              className="icon-button"
              data-active={clickThrough}
              onClick={() => void toggleClickThrough()}
              aria-pressed={clickThrough}
              title={clickThrough ? "关闭鼠标穿透（Ctrl+Shift+P）" : "开启鼠标穿透（Ctrl+Shift+P）"}
            >
              透
            </button>
          </>
        )}

        <button
          type="button"
          className="icon-button icon-button--close"
          onClick={close}
          title="退出程序"
          aria-label="退出程序"
        >
          ×
        </button>
      </div>
    </header>
  );
}

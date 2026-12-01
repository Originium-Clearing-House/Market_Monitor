import { useEffect, useMemo, useState } from "react";
import { useApp } from "@/stores/app";
import { Field, Section, Segmented, Toggle } from "@/components/ui";
import { api, errorText } from "@/services/api";
import {
  KIND_LABEL,
  type AlertEvent,
  type AlertKind,
  type AppSettings,
  type Category,
  type HotkeyStatus,
  type Instrument,
} from "@/types";

const KINDS: { key: AlertKind; label: string }[] = [
  { key: "price_above", label: "价格高于" },
  { key: "price_below", label: "价格低于" },
  { key: "change_amount_up", label: "较基准上涨额" },
  { key: "change_amount_down", label: "较基准下跌额" },
  { key: "change_pct_up", label: "涨幅高于 %" },
  { key: "change_pct_down", label: "跌幅低于 %" },
];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`;
}

function formatTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString();
}

/**
 * A toast request accepted by the shell is not proof the user saw it: Focus
 * Assist or the app switch can still swallow it. Say only what is known.
 */
function notifyLabel(event: AlertEvent): string {
  switch (event.notifyResult) {
    case "accepted":
      return "请求已受理";
    case "suppressed":
      return "系统已限制";
    case "failed":
      return "发送失败";
    case "unknown":
      return "结果未知";
    default:
      return "未记录结果";
  }
}

/** First-run category picker + licence acknowledgement (spec §2.8). */
export function Onboarding() {
  const completeFirstRun = useApp((s) => s.completeFirstRun);
  const boot = useApp((s) => s.boot);
  const [selected, setSelected] = useState<string[]>(() => {
    const fallback = ["precious_metals", "china_gold"];
    return boot?.categories.filter((c) => fallback.includes(c.categoryId)).map((c) => c.categoryId) ?? [];
  });
  const [accept, setAccept] = useState(true);
  const [busy, setBusy] = useState(false);

  const categories: Category[] = boot?.categories ?? [];

  const toggle = (id: string) => {
    setSelected((current) =>
      current.includes(id) ? current.filter((x) => x !== id) : [...current, id]
    );
  };

  return (
    <div className="onboarding">
      <div className="onboarding__card">
        <header className="onboarding__head">
          <h1>BT Market Monitor</h1>
          <p>选择要监控的行情分类。未选择的分类不会发起任何采集请求。</p>
        </header>

        <div className="onboarding__grid">
          {categories.map((category) => (
            <button
              key={category.categoryId}
              type="button"
              className="onboarding__item"
              data-active={selected.includes(category.categoryId)}
              onClick={() => toggle(category.categoryId)}
            >
              <strong>{category.name}</strong>
              <span>{categoryHints[category.categoryId] ?? ""}</span>
            </button>
          ))}
        </div>

        <label className="onboarding__consent">
          <input type="checkbox" checked={accept} onChange={(e) => setAccept(e.target.checked)} />
          <span>
            我了解：V1.0 只使用公开免费接口，其许可条款未能取得可核验文本；仅作个人参考用途，
            不用于交易决策。应用会如实标注来源、市场时间与数据状态，不伪造实时行情。
          </span>
        </label>

        <footer className="onboarding__foot">
          <span className="dim">至少选择一个分类；之后可在设置里随时调整。</span>
          <button
            type="button"
            className="primary-button"
            disabled={busy || selected.length === 0}
            onClick={async () => {
              setBusy(true);
              await completeFirstRun(selected, accept);
              setBusy(false);
            }}
          >
            {busy ? "正在初始化…" : "开始监控"}
          </button>
        </footer>
      </div>
    </div>
  );
}

const categoryHints: Record<string, string> = {
  precious_metals: "XAU / XAG 国际现货",
  china_gold: "上金所 Au99.99 / Au(T+D)",
  industrial_metals: "铜铝锌现货与期货口径",
  energy: "WTI / Brent 近月",
  fx: "USD/CNY 与 USD/CNH 及价差",
  plastic_resins: "PVC / PP / PE / ABS / PS / PET / PC",
};

/** Settings drawer. */
export function SettingsPanel() {
  const settings = useApp((s) => s.settings);
  const saveSettings = useApp((s) => s.saveSettings);
  const updateState = useApp((s) => s.updateState);
  const updateVersion = useApp((s) => s.updateVersion);
  const updateNotes = useApp((s) => s.updateNotes);
  const updateProgress = useApp((s) => s.updateProgress);
  const updateError = useApp((s) => s.updateError);
  const checkUpdate = useApp((s) => s.checkUpdate);
  const installUpdate = useApp((s) => s.installUpdate);
  const setPanel = useApp((s) => s.setPanel);
  const diagnostics = useApp((s) => s.diagnostics);
  const loadDiagnostics = useApp((s) => s.loadDiagnostics);
  const [draft, setDraft] = useState<AppSettings | null>(settings);

  useEffect(() => setDraft(settings), [settings]);
  useEffect(() => {
    void loadDiagnostics();
  }, [loadDiagnostics]);

  const [hotkeys, setHotkeys] = useState<HotkeyStatus | null>(null);
  const refreshHotkeys = async () => {
    try {
      setHotkeys(await api.hotkeyStatus());
    } catch {
      /* advisory only */
    }
  };
  useEffect(() => {
    void refreshHotkeys();
  }, []);

  if (!draft) return null;

  const patch = (changes: Partial<AppSettings>) => setDraft({ ...draft, ...changes });

  return (
    <div className="panel">
      <header className="panel__head">
        <div className="panel__head-main">
          <button
            type="button"
            className="panel__back"
            onClick={() => setPanel("none")}
            aria-label="返回"
          >
            ←
          </button>
          <h2>设置</h2>
        </div>
        <button type="button" className="icon-button" onClick={() => setPanel("none")} aria-label="关闭">
          ×
        </button>
      </header>

      <div className="panel__body">
        <Section title="外观">
          <Field label="主题" hint="黑金为默认；浅色为香槟金">
            <Segmented
              options={[
                { key: "system", label: "跟随系统" },
                { key: "dark", label: "黑金" },
                { key: "light", label: "浅色" },
              ]}
              value={(draft.theme as "system" | "dark" | "light") ?? "system"}
              onChange={(next) => patch({ theme: next })}
            />
          </Field>
        </Section>

        <Section title="窗口">
          <Field label="D 模式背景不透明度" hint={`${Math.round(draft.backgroundOpacity * 100)}% · 仅影响背景层`}>
            <input
              type="range"
              min={40}
              max={100}
              value={Math.round(draft.backgroundOpacity * 100)}
              onChange={(e) => patch({ backgroundOpacity: Number(e.target.value) / 100 })}
            />
          </Field>
          <Field label="默认置顶">
            <Toggle checked={draft.alwaysOnTop} onChange={(next) => patch({ alwaysOnTop: next })} />
          </Field>
          <Field label="开机启动" hint="Windows 登录后自动运行">
            <Toggle checked={draft.autostart} onChange={(next) => patch({ autostart: next })} />
          </Field>
        </Section>

        <Section title="采集">
          <Field label="轮询间隔（秒）" hint="5–600 秒；来源最小间隔优先">
            <input
              type="number"
              min={5}
              max={600}
              value={draft.pollIntervalSecs}
              onChange={(e) => patch({ pollIntervalSecs: Number(e.target.value) })}
            />
          </Field>
          <Field label="FX 同步窗口（秒）" hint="在岸/离岸价差超过该时间差则标注不同步">
            <input
              type="number"
              min={5}
              max={3600}
              value={draft.fxSyncWindowSecs}
              onChange={(e) => patch({ fxSyncWindowSecs: Number(e.target.value) })}
            />
          </Field>
          <Field
            label="未核实许可来源采集"
            hint="关闭后立即停止请求，界面只保留本地历史"
          >
            <Toggle
              checked={draft.acceptUnverifiedLicense}
              onChange={(next) => patch({ acceptUnverifiedLicense: next })}
            />
          </Field>
          <button type="button" className="ghost-button" onClick={() => setPanel("categories")}>
            管理分类与品种
          </button>
        </Section>

        <Section title="历史与备份">
          <Field label="默认保存期限（天）" hint="留空 = 永久保存，不自动清理">
            <input
              type="number"
              min={1}
              max={3650}
              placeholder="永久"
              value={draft.defaultRetentionDays ?? ""}
              onChange={(e) =>
                patch({
                  defaultRetentionDays: e.target.value === "" ? null : Number(e.target.value),
                })
              }
            />
          </Field>
          <Field label="每日自动备份">
            <Toggle checked={draft.backupEnabled} onChange={(next) => patch({ backupEnabled: next })} />
          </Field>
          <Field label="保留备份份数" hint="1–60；只删最旧的">
            <input
              type="number"
              min={1}
              max={60}
              value={draft.backupKeep}
              onChange={(e) => patch({ backupKeep: Number(e.target.value) })}
            />
          </Field>
          <Field label="备份目录" hint="留空使用应用数据目录下的 backups">
            <input
              type="text"
              placeholder="默认目录"
              value={draft.backupDir ?? ""}
              onChange={(e) => patch({ backupDir: e.target.value === "" ? null : e.target.value })}
            />
          </Field>
        </Section>

        <Section title="快捷键">
          <Field label="显示 / 隐藏">
            <input
              type="text"
              value={draft.hotkeyShowHide}
              onChange={(e) => patch({ hotkeyShowHide: e.target.value })}
            />
          </Field>
          <Field label="鼠标穿透">
            <input
              type="text"
              value={draft.hotkeyClickThrough}
              onChange={(e) => patch({ hotkeyClickThrough: e.target.value })}
            />
          </Field>
          <p className="hint">
            修改后立即重新注册；若被其它程序占用，下方会显示冲突原因，并给出可直接使用的备用组合。
          </p>
          {hotkeys && (!hotkeys.showHideOk || !hotkeys.clickThroughOk) && (
            <div className="notify-banner" data-tone="warn" role="status">
              <strong>快捷键注册失败</strong>
              <span>
                {hotkeys.error ?? "组合可能已被其它程序占用"}。
                可改用下面的备用组合，保存后立即生效。
              </span>
              <div className="hotkey-alternatives">
                {!hotkeys.showHideOk && (
                  <button
                    type="button"
                    className="ghost-button"
                    onClick={() => patch({ hotkeyShowHide: "Ctrl+Alt+Shift+G" })}
                  >
                    显示/隐藏 → Ctrl+Alt+Shift+G
                  </button>
                )}
                {!hotkeys.clickThroughOk && (
                  <button
                    type="button"
                    className="ghost-button"
                    onClick={() => patch({ hotkeyClickThrough: "Ctrl+Alt+Shift+P" })}
                  >
                    鼠标穿透 → Ctrl+Alt+Shift+P
                  </button>
                )}
              </div>
            </div>
          )}
        </Section>

        <Section title="版本更新">
          <Field label="当前版本">
            <span className="mono">{diagnostics?.version ?? "—"}</span>
          </Field>
          <div className="update-actions">
            <button
              type="button"
              className="ghost-button"
              disabled={updateState === "checking" || updateState === "downloading"}
              onClick={() => void checkUpdate()}
            >
              {updateState === "checking" ? "检查中…" : "检查更新"}
            </button>
            {updateState === "available" && (
              <button type="button" className="primary-button" onClick={() => void installUpdate()}>
                下载并安装 {updateVersion}
              </button>
            )}
          </div>
          {updateState === "latest" && <p className="hint">已是最新版本。</p>}
          {updateState === "downloading" && (
            <p className="hint">正在下载更新… {updateProgress}%</p>
          )}
          {updateState === "available" && updateNotes && (
            <p className="hint update-notes">{updateNotes}</p>
          )}
          {updateState === "error" && (
            <p className="hint update-error">检查或安装失败：{updateError}</p>
          )}
          <p className="hint">
            更新包由发布时签名的公钥校验，未通过校验的包不会被安装；下载完成后会自动重启应用。
          </p>
        </Section>

        {diagnostics && (
          <Section title="运行信息">
            <dl className="facts facts--tight">
              <dt>版本</dt>
              <dd>{diagnostics.version}</dd>
              <dt>数据库</dt>
              <dd className="mono wrap">{diagnostics.dbPath}</dd>
              <dt>数据库大小</dt>
              <dd>{formatBytes(diagnostics.dbSizeBytes)}</dd>
              <dt>报价行数</dt>
              <dd>{diagnostics.quoteRows.toLocaleString()}</dd>
              <dt>预警事件</dt>
              <dd>{diagnostics.alertRows.toLocaleString()}</dd>
              <dt>日志目录</dt>
              <dd className="mono wrap">{diagnostics.logDir}</dd>
            </dl>
          </Section>
        )}
      </div>

      <footer className="panel__foot">
        <button type="button" className="ghost-button" onClick={() => setDraft(settings)}>
          还原
        </button>
        <button
          type="button"
          className="primary-button"
          onClick={async () => {
            await saveSettings(draft);
            void refreshHotkeys();
          }}
        >
          保存设置
        </button>
      </footer>
    </div>
  );
}

/** Alerts drawer: create rules and review trigger history. */
export function AlertsPanel() {
  const instruments = useApp((s) => s.instruments);
  const alerts = useApp((s) => s.alerts);
  const events = useApp((s) => s.events);
  const selectedId = useApp((s) => s.selectedId);
  const createAlert = useApp((s) => s.createAlert);
  const updateAlert = useApp((s) => s.updateAlert);
  const toggleAlert = useApp((s) => s.toggleAlert);
  const deleteAlert = useApp((s) => s.deleteAlert);
  const setPanel = useApp((s) => s.setPanel);
  const notificationState = useApp((s) => s.notificationState);
  const unreadAlerts = useApp((s) => s.unreadAlerts);
  const acknowledgeAlerts = useApp((s) => s.acknowledgeAlerts);

  const [instrumentId, setInstrumentId] = useState(selectedId ?? instruments[0]?.instrumentId ?? "");
  const [kind, setKind] = useState<AlertKind>("price_above");
  const [threshold, setThreshold] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  // Editing loads the rule into the same form instead of opening a second modal:
  // one place to change a condition, and the button label says which action it is.
  const [editingId, setEditingId] = useState<string | null>(null);

  const nameOf = useMemo(() => {
    const map = new Map<string, Instrument>();
    instruments.forEach((i) => map.set(i.instrumentId, i));
    return (id: string) => map.get(id)?.displayName ?? id;
  }, [instruments]);

  return (
    <div className="panel">
      <header className="panel__head">
        <div className="panel__head-main">
          <button
            type="button"
            className="panel__back"
            onClick={() => setPanel("none")}
            aria-label="返回"
          >
            ←
          </button>
          <h2>价格预警</h2>
        </div>
        <button type="button" className="icon-button" onClick={() => setPanel("none")} aria-label="关闭">
          ×
        </button>
      </header>

      <div className="panel__body">
        {notificationState && notificationState.verdict === "restricted" && (
          <div className="notify-banner" data-tone="warn" role="status">
            <strong>系统通知当前弹不出来</strong>
            <span>
              {notificationState.detail}。规则仍然生效，触发时会在窗口内提示；
              需要系统弹窗请在「设置 → 系统 → 通知」允许本应用。
            </span>
          </div>
        )}
        <Section title="新建规则">
          <Field label="品种">
            <select value={instrumentId} onChange={(e) => setInstrumentId(e.target.value)}>
              {instruments.map((item) => (
                <option key={item.instrumentId} value={item.instrumentId}>
                  {item.displayName}
                </option>
              ))}
            </select>
          </Field>
          <Field label="条件">
            <select value={kind} onChange={(e) => setKind(e.target.value as AlertKind)}>
              {KINDS.map((item) => (
                <option key={item.key} value={item.key}>
                  {item.label}
                </option>
              ))}
            </select>
          </Field>
          <Field label="阈值" hint={kind.includes("pct") ? "百分数，例如 1.5 表示 1.5%" : "价格或涨跌额"}>
            <input
              type="text"
              inputMode="decimal"
              value={threshold}
              placeholder="0.00"
              onChange={(e) => setThreshold(e.target.value)}
            />
          </Field>
          <Field label="备注（可选）">
            <input type="text" value={note} onChange={(e) => setNote(e.target.value)} maxLength={80} />
          </Field>
          <button
            type="button"
            className="primary-button"
            disabled={busy || !threshold}
            onClick={async () => {
              setBusy(true);
              const ok = editingId
                ? await updateAlert(editingId, kind, threshold, note || undefined)
                : await createAlert(instrumentId, kind, threshold, note || undefined);
              setBusy(false);
              if (ok) {
                setThreshold("");
                setNote("");
                setEditingId(null);
              }
            }}
          >
            {busy ? "保存中…" : editingId ? "保存修改" : "创建规则"}
          </button>
          {editingId && (
            <button
              type="button"
              className="ghost-button"
              onClick={() => {
                setEditingId(null);
                setThreshold("");
                setNote("");
              }}
            >
              取消编辑
            </button>
          )}
          <p className="hint">
            规则首次满足时通知一次；条件回到正常侧后重新布防。陈旧/错误数据不会触发。
          </p>
        </Section>

        <Section title={`已有规则（${alerts.length}）`}>
          {alerts.length === 0 ? (
            <p className="hint">还没有规则。</p>
          ) : (
            <ul className="rule-list">
              {alerts.map((rule) => (
                <li key={rule.ruleId} className="rule">
                  <div className="rule__main">
                    <strong>{nameOf(rule.instrumentId)}</strong>
                    <span>
                      {KIND_LABEL[rule.kind]} {rule.threshold}
                    </span>
                    <span className="dim">
                      {rule.armed ? "布防中" : "已触发"} · {rule.note ?? "无备注"}
                    </span>
                  </div>
                  <div className="rule__actions">
                    <Toggle
                      checked={rule.enabled}
                      onChange={(next) => void toggleAlert(rule.ruleId, next)}
                      label="启用"
                    />
                    <button
                      type="button"
                      className="ghost-button"
                      onClick={() => {
                        setEditingId(rule.ruleId);
                        setInstrumentId(rule.instrumentId);
                        setKind(rule.kind);
                        setThreshold(rule.threshold);
                        setNote(rule.note ?? "");
                      }}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      className="ghost-button ghost-button--danger"
                      onClick={() => void deleteAlert(rule.ruleId)}
                    >
                      删除
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title={`触发记录（${events.length}）`}>
          <div className="event-list__head">
            <span className="hint">记录会保留；未读条目在标题栏计数</span>
            <button
              type="button"
              className="ghost-button"
              disabled={unreadAlerts === 0}
              onClick={() => void acknowledgeAlerts()}
            >
              全部标为已读
            </button>
          </div>
          {events.length === 0 ? (
            <p className="hint">暂无触发记录。</p>
          ) : (
            <ul className="event-list">
              {events.slice(0, 50).map((event) => (
                <li key={event.eventId} className="event" data-unread={!event.acknowledged}>
                  <span className="event__time">{formatTime(event.triggerTimeMs)}</span>
                  <span className="event__detail">
                    {!event.acknowledged && <span className="event__dot" aria-label="未读" />}
                    {nameOf(event.instrumentId)} · {KIND_LABEL[event.kind]} {event.threshold} · 触发价{" "}
                    {event.triggerPrice}
                  </span>
                  <span
                    className="event__flag"
                    data-tone={event.notifyResult === "accepted" ? "ok" : "warn"}
                    title={event.notifyError ?? undefined}
                  >
                    {notifyLabel(event)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </Section>
      </div>
    </div>
  );
}

/** Backup + export drawer. */
export function BackupPanel() {
  const backups = useApp((s) => s.backups);
  const instruments = useApp((s) => s.instruments);
  const watchlist = useApp((s) => s.watchlist);
  const createBackup = useApp((s) => s.createBackup);
  const restoreBackup = useApp((s) => s.restoreBackup);
  const loadBackups = useApp((s) => s.loadBackups);
  const exportData = useApp((s) => s.exportData);
  const setPanel = useApp((s) => s.setPanel);
  const showToast = useApp((s) => s.showToast);

  const [scope, setScope] = useState<"watchlist" | "all" | "single">("watchlist");
  const [single, setSingle] = useState(instruments[0]?.instrumentId ?? "");
  const [format, setFormat] = useState<"csv" | "xlsx">("csv");
  const [hours, setHours] = useState(24);
  const [exporting, setExporting] = useState(false);
  // Restoring overwrites the live database on next start, so it takes an
  // explicit second click; the prompt withdraws itself after a few seconds.
  const [confirmPath, setConfirmPath] = useState<string | null>(null);

  useEffect(() => {
    if (!confirmPath) return;
    const timer = window.setTimeout(() => setConfirmPath(null), 6000);
    return () => window.clearTimeout(timer);
  }, [confirmPath]);

  useEffect(() => {
    void loadBackups();
  }, [loadBackups]);

  const ids = scope === "all" ? [] : scope === "single" ? [single] : watchlist;

  return (
    <div className="panel">
      <header className="panel__head">
        <div className="panel__head-main">
          <button
            type="button"
            className="panel__back"
            onClick={() => setPanel("none")}
            aria-label="返回"
          >
            ←
          </button>
          <h2>备份与导出</h2>
        </div>
        <button type="button" className="icon-button" onClick={() => setPanel("none")} aria-label="关闭">
          ×
        </button>
      </header>

      <div className="panel__body">
        <Section title="数据库备份">
          <div className="row">
            <button type="button" className="primary-button" onClick={() => void createBackup("手动备份")}>
              立即备份
            </button>
            <span className="hint">使用 SQLite 在线备份 API，并执行 integrity_check</span>
          </div>
          {backups.length === 0 ? (
            <p className="hint">还没有备份记录。</p>
          ) : (
            <ul className="backup-list">
              {backups.map((record) => (
                <li key={record.backupId} className="backup">
                  <div className="backup__main">
                    <strong>{formatTime(record.createdAtMs)}</strong>
                    <span className="dim">
                      {formatBytes(record.sizeBytes)} · {record.note ?? "—"} ·{" "}
                      {record.integrityOk ? "完整性通过" : "完整性未知"}
                    </span>
                  </div>
                  <div className="backup__actions">
                    {confirmPath === record.path ? (
                      <span className="inline-confirm">
                        <span className="inline-confirm__text">覆盖当前数据库并重启生效？</span>
                        <button
                          type="button"
                          className="ghost-button ghost-button--danger"
                          onClick={() => {
                            setConfirmPath(null);
                            void restoreBackup(record.path);
                          }}
                        >
                          确认恢复
                        </button>
                        <button
                          type="button"
                          className="ghost-button"
                          onClick={() => setConfirmPath(null)}
                        >
                          取消
                        </button>
                      </span>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="ghost-button"
                          onClick={async () => {
                            const ok = await api.verifyBackup(record.path);
                            showToast(
                              ok ? "备份校验通过" : "备份校验失败",
                              ok ? "success" : "error"
                            );
                          }}
                        >
                          校验
                        </button>
                        <button
                          type="button"
                          className="ghost-button"
                          onClick={() => setConfirmPath(record.path)}
                        >
                          恢复
                        </button>
                        <button
                          type="button"
                          className="ghost-button"
                          onClick={() =>
                            void api
                              .revealPath(record.path)
                              .catch((e) => showToast(errorText(e), "error"))
                          }
                        >
                          定位
                        </button>
                      </>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="导出历史报价">
          <Field label="范围">
            <Segmented
              options={[
                { key: "watchlist", label: "自选" },
                { key: "all", label: "全部" },
                { key: "single", label: "单品种" },
              ]}
              value={scope}
              onChange={setScope}
            />
          </Field>
          {scope === "single" && (
            <Field label="品种">
              <select value={single} onChange={(e) => setSingle(e.target.value)}>
                {instruments.map((item) => (
                  <option key={item.instrumentId} value={item.instrumentId}>
                    {item.displayName}
                  </option>
                ))}
              </select>
            </Field>
          )}
          <Field label="时间范围">
            <select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
              <option value={6}>最近 6 小时</option>
              <option value={24}>最近 24 小时</option>
              <option value={72}>最近 3 天</option>
              <option value={168}>最近 7 天</option>
              <option value={720}>最近 30 天</option>
            </select>
          </Field>
          <Field label="格式">
            <Segmented
              options={[
                { key: "csv", label: "CSV" },
                { key: "xlsx", label: "Excel" },
              ]}
              value={format}
              onChange={setFormat}
            />
          </Field>
          <button
            type="button"
            className="primary-button"
            disabled={exporting}
            onClick={async () => {
              setExporting(true);
              const to = Date.now();
              await exportData(ids, to - hours * 3_600_000, to, format);
              setExporting(false);
            }}
          >
            {exporting ? "导出中…" : "导出"}
          </button>
          <p className="hint">导出保留币种、单位、来源、报价时间与数据状态；CSV 已做公式注入转义。</p>
        </Section>
      </div>
    </div>
  );
}

/** Category + instrument management drawer. */
export function CategoriesPanel() {
  const boot = useApp((s) => s.boot);
  const instruments = useApp((s) => s.instruments);
  const toggleCategory = useApp((s) => s.toggleCategory);
  const toggleInstrument = useApp((s) => s.toggleInstrument);
  const setPanel = useApp((s) => s.setPanel);
  const [openCategory, setOpenCategory] = useState<string | null>(
    boot?.categories[0]?.categoryId ?? null
  );

  const categories = boot?.categories ?? [];

  return (
    <div className="panel">
      <header className="panel__head">
        <div className="panel__head-main">
          <button
            type="button"
            className="panel__back"
            onClick={() => setPanel("none")}
            aria-label="返回"
          >
            ←
          </button>
          <h2>分类与品种</h2>
        </div>
        <button type="button" className="icon-button" onClick={() => setPanel("none")} aria-label="关闭">
          ×
        </button>
      </header>

      <div className="panel__body">
        {categories.map((category) => {
          const list = instruments.filter((i) => i.categoryId === category.categoryId);
          const open = openCategory === category.categoryId;
          return (
            <Section
              key={category.categoryId}
              title={category.name}
              extra={
                <Toggle
                  checked={category.enabled}
                  onChange={(next) => void toggleCategory(category.categoryId, next)}
                  label={`${category.name}启用`}
                />
              }
            >
              <button
                type="button"
                className="ghost-button"
                onClick={() => setOpenCategory(open ? null : category.categoryId)}
              >
                {open ? "收起品种" : `展开 ${list.length} 个品种`}
              </button>
              {open && (
                <ul className="instrument-list">
                  {list.map((item) => (
                    <li key={item.instrumentId} className="instrument">
                      <div className="instrument__main">
                        <strong>{item.displayName}</strong>
                        <span className="dim">
                          {item.symbol} · {item.quoteType === "futures_continuous" ? "期货口径" : "现货/汇率"} ·{" "}
                          {item.availability === "available" ? item.sourceSymbol : "无可用来源"}
                        </span>
                      </div>
                      <Toggle
                        checked={item.collectionEnabled && item.availability === "available"}
                        disabled={item.availability !== "available"}
                        onChange={(next) => void toggleInstrument(item.instrumentId, next)}
                        label={`${item.displayName}采集`}
                      />
                    </li>
                  ))}
                </ul>
              )}
            </Section>
          );
        })}
        <p className="hint">
          关闭分类会停止该分类下所有请求，但不会删除历史与预警规则；再次开启会恢复品种原有开关状态。
        </p>
      </div>
    </div>
  );
}


import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { useApp, instrumentById } from "@/stores/app";
import {
  ageLabel,
  Change,
  EmptyHint,
  PriceText,
  Sparkline,
  StatusBadge,
  StatusDot,
} from "@/components/ui";
import { api } from "@/services/api";
import { STATUS_LABEL, TIMEFRAMES, type CompactSpan, type FxSpread, type Instrument, type QuoteView } from "@/types";

// The chart (and therefore ECharts) is only needed in B mode, so it loads on
// demand: A/D users never download the charting bundle.
const PriceChart = lazy(() =>
  import("@/features/PriceChart").then((module) => ({ default: module.PriceChart }))
);

function quoteFor(quotes: QuoteView[], id: string): QuoteView | undefined {
  return quotes.find((q) => q.instrumentId === id);
}

/**
 * Session-local price history for the micro sparklines.
 *
 * Fed by the live quote stream only: nothing is replayed from the database and
 * nothing is synthesised, so a cold start legitimately shows no trend yet. Each
 * sample keeps its observation time so the card can filter to a window without
 * pretending the buffer is a historical series.
 */
interface PriceSample {
  t: number;
  v: number;
}

const sessionHistory = new Map<string, PriceSample[]>();

function usePriceHistory(quotes: QuoteView[]): Record<string, PriceSample[]> {
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let changed = false;
    for (const quote of quotes) {
      const value = Number(quote.price);
      if (!Number.isFinite(value)) continue;
      const list = sessionHistory.get(quote.instrumentId) ?? [];
      if (list.length === 0 || list[list.length - 1].v !== value) {
        list.push({ t: Date.now(), v: value });
        if (list.length > 120) list.shift();
        sessionHistory.set(quote.instrumentId, list);
        changed = true;
      }
    }
    if (changed) setVersion((n) => n + 1);
  }, [quotes]);

  return useMemo(() => {
    const out: Record<string, PriceSample[]> = {};
    sessionHistory.forEach((values, id) => {
      out[id] = values;
    });
    return out;
    // `version` is the dependency that changes when a new sample lands.
  }, [version]);
}

/** Values inside the selected observation window; "tick" keeps everything. */
function historyValues(samples: PriceSample[] | undefined, span: CompactSpan): number[] {
  if (!samples || samples.length === 0) return [];
  if (span === "tick") return samples.map((sample) => sample.v);
  const width = span === "1h" ? 3_600_000 : 86_400_000;
  const cutoff = Date.now() - width;
  return samples.filter((sample) => sample.t >= cutoff).map((sample) => sample.v);
}

/** 199136.000 -> 19.9万; keeps non-numeric source strings untouched. */
function compactNumber(text: string | null | undefined): string {
  if (text === null || text === undefined || text === "") return "—";
  const value = Number(text);
  if (!Number.isFinite(value)) return text;
  const abs = Math.abs(value);
  if (abs >= 1e8) return `${(value / 1e8).toFixed(2)}亿`;
  if (abs >= 1e4) return `${(value / 1e4).toFixed(1)}万`;
  return Number.isInteger(value) ? String(value) : value.toFixed(0);
}

function priceOrDash(value: string | null | undefined): string {
  return value === null || value === undefined || value === "" ? "—" : value;
}

function sourceLabel(sourceId: string | null | undefined): string {
  if (!sourceId) return "无来源";
  if (sourceId === "sina") return "新浪财经";
  if (sourceId === "goldapi") return "gold-api";
  if (sourceId === "tencent") return "腾讯行情";
  return sourceId;
}

function referenceLabel(type: string | null | undefined): string {
  if (type === "settlement") return "昨结算";
  if (type === "close") return "昨收";
  if (type === "local_last_quote") return "本地上一报价";
  return "无基准";
}

/** Only show the exchange symbol when the display name does not already carry it. */
function showSymbol(instrument: Instrument): boolean {
  return !instrument.displayName.includes(instrument.symbol);
}

/** A — compact list. */
export function CompactView() {
  const watchlist = useApp((s) => s.watchlist);
  const quotes = useApp((s) => s.quotes);
  const instruments = useApp((s) => s.instruments);
  const collector = useApp((s) => s.collector);
  const refreshing = useApp((s) => s.refreshing);
  const refreshQuotes = useApp((s) => s.refreshQuotes);
  const setSelected = useApp((s) => s.setSelected);
  const setMode = useApp((s) => s.setMode);
  const compactSpan = useApp((s) => s.compactSpan);
  const setCompactSpan = useApp((s) => s.setCompactSpan);
  const history = usePriceHistory(quotes);

  const rows = watchlist
    .map((id) => ({ instrument: instrumentById(instruments, id), quote: quoteFor(quotes, id) }))
    .filter((row) => row.instrument);

  if (rows.length === 0) {
    return (
      <div className="compact compact--empty">
        <EmptyHint>自选为空。到详情页把品种加入自选，这里就会显示报价。</EmptyHint>
        <button type="button" className="ghost-button" onClick={() => void setMode("B")}>
          去选品种
        </button>
      </div>
    );
  }

  if (rows.every((row) => !row.quote)) {
    return (
      <div className="compact compact--empty">
        <span className="loading-dots" aria-hidden>
          <i />
          <i />
          <i />
        </span>
        <span className="compact__waiting">
          {collector ? "采集已启动，等待首批报价返回…" : "正在获取首批报价…"}
        </span>
        <button
          type="button"
          className="ghost-button"
          disabled={refreshing}
          onClick={() => void refreshQuotes()}
        >
          {refreshing ? "刷新中…" : "立即刷新"}
        </button>
      </div>
    );
  }

  const staleCount = rows.filter(
    (row) => row.quote?.dataStatus === "STALE" || row.quote?.dataStatus === "ERROR"
  ).length;

  return (
    <div className="compact">
      <div className="compact__pulse">
        <span className="compact__pulse-dot" data-tone={staleCount > 0 ? "warn" : "ok"} aria-hidden />
        <span>{rows.length} 个品种</span>
        <span className="dim">{staleCount > 0 ? `${staleCount} 个数据陈旧` : "数据正常"}</span>
        <div className="compact__span" role="group" aria-label="走势窗口">
          {(["tick", "1h", "1d"] as const).map((span) => (
            <button
              key={span}
              type="button"
              data-active={compactSpan === span}
              onClick={() => setCompactSpan(span)}
            >
              {span === "tick" ? "分时" : span === "1h" ? "1时" : "日"}
            </button>
          ))}
        </div>
        <span className="compact__clock">
          {new Date().toLocaleTimeString("zh-CN", { hour12: false })}
        </span>
      </div>
      <div className="compact__grid">
        {rows.map(({ instrument, quote }) => {
          const item = instrument as Instrument;
          const muted = quote?.dataStatus === "STALE" || quote?.dataStatus === "ERROR";
          return (
            <button
              key={item.instrumentId}
              type="button"
              className="quote-card"
              data-muted={muted ? "true" : undefined}
              onClick={() => {
                setSelected(item.instrumentId);
                void setMode("D");
              }}
              title={`${item.displayName} · ${item.quoteUnit} · 点击查看详情`}
            >
              <span className="quote-card__top">
                <span className="quote-card__name">{item.displayName}</span>
                {showSymbol(item) && (
                  <span className="quote-card__code">{item.symbol}</span>
                )}
              </span>
              <span className="quote-card__price">
                {quote ? (
                  <PriceText quote={quote} scale={item.priceScale} />
                ) : (
                  <span className="dim">—</span>
                )}
              </span>
              <span className="quote-card__bottom">
                <span className="quote-card__change">
                  {quote ? (
                    <Change value={quote.changePct} suffix="%" />
                  ) : (
                    <span className="dim">未采集</span>
                  )}
                </span>
                <Sparkline
                  values={historyValues(history[item.instrumentId], compactSpan)}
                  width={64}
                  height={16}
                  tone={
                    quote?.changePct == null
                      ? "flat"
                      : Number(quote.changePct) > 0
                        ? "up"
                        : Number(quote.changePct) < 0
                          ? "down"
                          : "flat"
                  }
                  title={`${item.displayName}：本次运行内 ${
                    historyValues(history[item.instrumentId], compactSpan).length
                  } 个价格点（窗口：${
                    compactSpan === "tick" ? "全部" : compactSpan === "1h" ? "最近 1 小时" : "最近 24 小时"
                  }）`}
                />
              </span>
            </button>
          );
        })}
      </div>
      <div className="compact__foot">
        <span>来源：{sourceLabel(rows[0]?.instrument?.sourceId)}</span>
        <span className="dim">点击卡片查看详情</span>
      </div>
    </div>
  );
}

/** D — single-instrument card: big trend, facts, unread badge. */
export function GlassView() {
  const watchlist = useApp((s) => s.watchlist);
  const quotes = useApp((s) => s.quotes);
  const instruments = useApp((s) => s.instruments);
  const windowState = useApp((s) => s.windowState);
  const setOpacity = useApp((s) => s.setOpacity);
  const collector = useApp((s) => s.collector);
  const selectedId = useApp((s) => s.selectedId);
  const setSelected = useApp((s) => s.setSelected);
  const setPanel = useApp((s) => s.setPanel);
  const unreadAlerts = useApp((s) => s.unreadAlerts);
  const compactSpan = useApp((s) => s.compactSpan);
  const history = usePriceHistory(quotes);

  const rows = watchlist
    .map((id) => ({ instrument: instrumentById(instruments, id), quote: quoteFor(quotes, id) }))
    .filter((row) => row.instrument);

  const opacity = Math.round((windowState?.backgroundOpacity ?? 0.85) * 100);

  if (rows.length === 0) {
    return (
      <div className="glass glass--empty">
        <EmptyHint>自选为空</EmptyHint>
      </div>
    );
  }

  const current =
    rows.find((row) => row.instrument!.instrumentId === selectedId) ?? rows[0];
  const item = current.instrument as Instrument;
  const quote = current.quote;
  const tone =
    quote?.changePct == null
      ? "flat"
      : Number(quote.changePct) > 0
        ? "up"
        : Number(quote.changePct) < 0
          ? "down"
          : "flat";
  const stale = quote?.dataStatus === "STALE" || quote?.dataStatus === "ERROR";
  const samples = historyValues(history[item.instrumentId], compactSpan);
  const spanLabel =
    compactSpan === "tick" ? "全部观察点" : compactSpan === "1h" ? "最近 1 小时" : "最近 24 小时";

  return (
    <div className="glass">
      <div className="glass__switch" role="tablist" aria-label="自选品种">
        {rows.map((row) => {
          const entry = row.instrument as Instrument;
          return (
            <button
              key={entry.instrumentId}
              type="button"
              role="tab"
              aria-selected={entry.instrumentId === item.instrumentId}
              className="glass__chip"
              data-active={entry.instrumentId === item.instrumentId}
              onClick={() => setSelected(entry.instrumentId)}
            >
              {entry.displayName}
            </button>
          );
        })}
      </div>

      <div className="glass__hero" data-muted={stale ? "true" : undefined}>
        <div className="glass__hero-head">
          <span className="glass__hero-name">{item.displayName}</span>
          <span className="glass__hero-code">
            {item.symbol} · {item.quoteUnit}
          </span>
          {quote ? <StatusDot status={quote.dataStatus} label={item.displayName} /> : null}
        </div>
        <div className="glass__hero-price">
          {quote ? (
            <>
              <PriceText quote={quote} scale={item.priceScale} />
              <Change value={quote.changePct} suffix="%" />
            </>
          ) : (
            <span className="dim">等待首次采集</span>
          )}
        </div>
        <div className="glass__hero-chart">
          {samples.length < 3 ? (
            <span className="glass__hero-hint">
              本次运行内走势点不足 3 个，采集几次后自动出现
            </span>
          ) : (
            <Sparkline
              values={samples}
              width={392}
              height={112}
              tone={tone}
              title={`${item.displayName}：${spanLabel}内 ${samples.length} 个价格点（非历史曲线）`}
            />
          )}
        </div>
        <div className="glass__hero-meta">
          <span>{referenceLabel(quote?.referenceType)}：{quote?.referencePrice ?? "—"}</span>
          <span>
            {spanLabel} · {quote ? ageLabel(quote.ageMs) : "未采集"}
          </span>
        </div>
      </div>

      <div className="glass__facts">
        <div>
          <span>今开</span>
          <b>{priceOrDash(quote?.open)}</b>
        </div>
        <div>
          <span>最高</span>
          <b>{priceOrDash(quote?.high)}</b>
        </div>
        <div>
          <span>最低</span>
          <b>{priceOrDash(quote?.low)}</b>
        </div>
        <div>
          <span>量</span>
          <b>{compactNumber(quote?.volume)}</b>
        </div>
      </div>

      <button
        type="button"
        className="glass__alerts"
        onClick={() => setPanel("alerts")}
        title="打开预警面板"
      >
        <span className="glass__alerts-dot" data-empty={unreadAlerts === 0 ? "true" : undefined} aria-hidden />
        <span>{unreadAlerts > 0 ? `${unreadAlerts} 条未读预警` : "暂无未读预警"}</span>
        <span className="dim">查看记录</span>
      </button>

      <div className="glass__footer">
        <label className="opacity-control">
          <span className="opacity-control__label">背景</span>
          <input
            type="range"
            min={40}
            max={100}
            step={1}
            value={opacity}
            onChange={(event) => void setOpacity(Number(event.target.value) / 100)}
            aria-label="背景不透明度"
          />
          <span className="opacity-control__value">{opacity}%</span>
        </label>
        <div className="glass__meta">
          <span data-tone={windowState?.glassApplied ? "ok" : "warn"}>
            {windowState?.glassApplied ? "原生亚克力" : "半透明降级"}
          </span>
          <span className="dim">
            {collector?.ok === false ? `采集异常 ${collector.error ?? ""}` : "采集正常"}
          </span>
        </div>
      </div>
    </div>
  );
}

/** B — detail view with chart and quote facts. */
export function DetailView() {
  const selectedId = useApp((s) => s.selectedId);
  const instruments = useApp((s) => s.instruments);
  const quotes = useApp((s) => s.quotes);
  const watchlist = useApp((s) => s.watchlist);
  const timeframe = useApp((s) => s.timeframe);
  const setTimeframe = useApp((s) => s.setTimeframe);
  const setSelected = useApp((s) => s.setSelected);
  const addWatch = useApp((s) => s.addWatch);
  const removeWatch = useApp((s) => s.removeWatch);
  const moveWatch = useApp((s) => s.moveWatch);
  const setRetention = useApp((s) => s.setRetention);
  const setPanel = useApp((s) => s.setPanel);
  const events = useApp((s) => s.events);
  const unreadAlerts = useApp((s) => s.unreadAlerts);

  const instrument = useMemo(
    () => instruments.find((i) => i.instrumentId === selectedId) ?? instruments[0],
    [instruments, selectedId]
  );
  const quote = instrument ? quoteFor(quotes, instrument.instrumentId) : undefined;
  const inWatchlist = instrument ? watchlist.includes(instrument.instrumentId) : false;
  const [query, setQuery] = useState("");
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return instruments;
    return instruments.filter(
      (item) =>
        item.displayName.toLowerCase().includes(needle) ||
        item.symbol.toLowerCase().includes(needle)
    );
  }, [instruments, query]);

  // The professional view is a per-user reading preference, not product data:
  // it is persisted locally so it never touches the database or the exporter.
  const [pro, setPro] = useState(() => localStorage.getItem("btmm.proView") === "1");
  const togglePro = () => {
    const next = !pro;
    localStorage.setItem("btmm.proView", next ? "1" : "0");
    setPro(next);
  };

  const proRows = useMemo(() => {
    if (!instrument) return [];
    const ids = watchlist.includes(instrument.instrumentId)
      ? watchlist
      : [instrument.instrumentId, ...watchlist];
    return ids
      .map((id) => ({ instrument: instrumentById(instruments, id), quote: quoteFor(quotes, id) }))
      .filter((row): row is { instrument: Instrument; quote: QuoteView | undefined } =>
        Boolean(row.instrument)
      );
  }, [watchlist, instruments, quotes, instrument]);

  if (!instrument) {
    return <EmptyHint>没有可显示的品种</EmptyHint>;
  }

  return (
    <div className="detail">
      <aside className="detail__rail">
        <input
          className="detail__search"
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="搜索品种 / 代码"
          aria-label="搜索品种或代码"
        />
        <div className="detail__picker" role="listbox" aria-label="品种列表">
          {filtered.slice(0, 60).map((item) => (
            <button
              key={item.instrumentId}
              type="button"
              role="option"
              aria-selected={item.instrumentId === instrument.instrumentId}
              className="detail__pick"
              data-active={item.instrumentId === instrument.instrumentId}
              onClick={() => setSelected(item.instrumentId)}
              title={item.displayName}
            >
              <span className="detail__pick-name">{item.displayName}</span>
              <span className="detail__pick-code">{item.symbol}</span>
              {item.availability !== "available" && (
                <span className="detail__pick-unavailable">不可用</span>
              )}
            </button>
          ))}
          {filtered.length === 0 && <p className="hint">没有匹配的品种</p>}
        </div>
        <div className="detail__quick">
          <button
            type="button"
            className="ghost-button"
            onClick={() =>
              inWatchlist
                ? void removeWatch(instrument.instrumentId)
                : void addWatch(instrument.instrumentId)
            }
          >
            {inWatchlist ? "★ 已在自选" : "☆ 加入自选"}
          </button>
          {inWatchlist && (
            <div className="detail__order">
              <button
                type="button"
                className="ghost-button"
                title="在自选中上移"
                aria-label="在自选中上移"
                onClick={() => void moveWatch(instrument.instrumentId, -1)}
              >
                ↑
              </button>
              <button
                type="button"
                className="ghost-button"
                title="在自选中下移"
                aria-label="在自选中下移"
                onClick={() => void moveWatch(instrument.instrumentId, 1)}
              >
                ↓
              </button>
            </div>
          )}
          <button type="button" className="ghost-button" onClick={() => setPanel("alerts")}>
            预警
          </button>
        </div>
      </aside>

      <section className="detail__main">
        <header className="detail__head">
          <div>
            <h2 className="detail__title">{instrument.displayName}</h2>
            <div className="detail__sub">
              {instrument.marketCode} · {instrument.quoteUnit} ·{" "}
              {instrument.quoteType === "futures_continuous" ? "期货口径" : "现货/汇率口径"}
              {quote ? (
                <>
                  {" · "}
                  <StatusBadge status={quote.dataStatus} />
                </>
              ) : null}
            </div>
          </div>
          <div className="detail__price-block">
            {quote ? (
              <>
                <PriceText quote={quote} scale={instrument.priceScale} />
                <div className="detail__delta">
                  <Change value={quote.change} />
                  <Change value={quote.changePct} suffix="%" />
                </div>
              </>
            ) : (
              <span className="dim">
                {instrument.availability === "available" ? "等待首次采集" : "不可用"}
              </span>
            )}
          </div>
        </header>

        <div className="detail__toolbar">
          <div className="segmented" role="group" aria-label="周期">
            {TIMEFRAMES.map((tf) => (
              <button
                key={tf.key}
                type="button"
                className="segmented__item"
                data-active={timeframe === tf.key}
                onClick={() => setTimeframe(tf.key)}
              >
                {tf.label}
              </button>
            ))}
          </div>
          <div className="detail__tools">
            <button
              type="button"
              className="ghost-button"
              data-active={pro}
              aria-pressed={pro}
              onClick={togglePro}
              title="在图表下方显示 买/卖/量/开/高/低 多列报价表"
            >
              专业视图
            </button>
            <button
              type="button"
              className="ghost-button"
              onClick={() => setPanel("backup")}
              title="导出与备份"
            >
              导出
            </button>
          </div>
        </div>

        {instrument.availability === "available" ? (
          <div className="detail__chart-wrap" data-pro={pro}>
            <Suspense
              fallback={<div className="chart__loading">正在加载图表模块…</div>}
            >
              <PriceChart
                instrumentId={instrument.instrumentId}
                timeframe={timeframe}
                unit={instrument.quoteUnit}
                change={quote?.changePct ?? null}
                reference={quote?.referencePrice ?? null}
                overlay={
                  instrument.instrumentId === "usdcny"
                    ? { instrumentId: "usdcnh", label: "离岸 USD/CNH" }
                    : instrument.instrumentId === "usdcnh"
                      ? { instrumentId: "usdcny", label: "在岸 USD/CNY" }
                      : null
                }
              />
            </Suspense>
            {pro && (
              <div className="detail__lower">
                <ProfessionalTable
                  rows={proRows}
                  selectedId={instrument.instrumentId}
                  onSelect={setSelected}
                />
                <AlertsMini
                  events={events.slice(0, 3)}
                  unread={unreadAlerts}
                  onOpen={() => setPanel("alerts")}
                />
              </div>
            )}
          </div>
        ) : (
          <div className="detail__unavailable">
            <strong>该品种暂无可用的合规免费来源</strong>
            <span>
              目录中保留此品种是为了如实反映覆盖范围；不会用其他品种或期货序列冒充它的现货报价。
            </span>
          </div>
        )}
      </section>

      <aside className="detail__facts">
        <h3 className="facts__title">报价</h3>
        <dl className="facts">
          <dt>最新价</dt>
          <dd>{quote ? `${quote.price} ${quote.unit}` : "—"}</dd>
          <dt>涨跌额 / 幅</dt>
          <dd>
            {quote ? (
              <span className="facts__pair">
                <Change value={quote.change} />
                <Change value={quote.changePct} suffix="%" />
              </span>
            ) : (
              "—"
            )}
          </dd>
          <dt>买价 / 卖价</dt>
          <dd>
            {quote?.bid || quote?.ask
              ? `${quote?.bid ?? "—"} / ${quote?.ask ?? "—"}`
              : "来源未提供"}
          </dd>
          <dt>今开</dt>
          <dd className="mono">{priceOrDash(quote?.open)}</dd>
          <dt>最高 / 最低</dt>
          <dd className="mono">
            {quote?.high || quote?.low
              ? `${priceOrDash(quote?.high)} / ${priceOrDash(quote?.low)}`
              : "来源未提供"}
          </dd>
          <dt>成交量</dt>
          <dd className="mono">{compactNumber(quote?.volume)}</dd>
        </dl>

        <h3 className="facts__title">基准与状态</h3>
        <dl className="facts">
          <dt>基准类型</dt>
          <dd>{referenceLabel(quote?.referenceType)}</dd>
          <dt>基准价</dt>
          <dd>{quote?.referencePrice ?? "—"}</dd>
          <dt>数据状态</dt>
          <dd>{quote ? STATUS_LABEL[quote.dataStatus] : "未采集"}</dd>
          <dt>数据年龄</dt>
          <dd>{quote ? ageLabel(quote.ageMs) : "—"}</dd>
        </dl>

        <h3 className="facts__title">时间与来源</h3>
        <dl className="facts">
          <dt>市场时间</dt>
          <dd>{quote ? new Date(quote.marketTimeMs).toLocaleString() : "—"}</dd>
          <dt>获取时间</dt>
          <dd>{quote ? new Date(quote.fetchedAtMs).toLocaleString() : "—"}</dd>
          <dt>来源</dt>
          <dd>{sourceLabel(quote?.sourceId ?? instrument.sourceId)}</dd>
          <dt>来源符号</dt>
          <dd className="mono">{instrument.sourceSymbol ?? "—"}</dd>
        </dl>

        <h3 className="facts__title">数据保留</h3>
        <dl className="facts">
          <dt>本品种保留</dt>
          <dd>
            <select
              className="facts__select"
              value={instrument.retentionDays ?? "default"}
              onChange={(event) =>
                void setRetention(
                  instrument.instrumentId,
                  event.target.value === "default" ? null : Number(event.target.value)
                )
              }
              aria-label="本品种数据保留期限"
            >
              <option value="default">按分类默认</option>
              <option value="7">7 天</option>
              <option value="30">30 天</option>
              <option value="90">90 天</option>
              <option value="365">1 年</option>
            </select>
          </dd>
        </dl>

        {(instrument.instrumentId === "usdcny" || instrument.instrumentId === "usdcnh") && <FxCard />}
      </aside>
    </div>
  );
}

/**
 * B-mode side card: the last few triggers, without stealing focus or opening a
 * panel on its own. Clicking it is the only way into the full alert history.
 */
function AlertsMini({
  events,
  unread,
  onOpen,
}: {
  events: { eventId: string; triggerTimeMs: number; triggerPrice: string; kind: string }[];
  unread: number;
  onOpen: () => void;
}) {
  return (
    <section className="alerts-mini" aria-label="最近触发记录">
      <header className="alerts-mini__head">
        <span>触发记录</span>
        <span className="alerts-mini__count" data-empty={unread === 0 ? "true" : undefined}>
          {unread > 0 ? `${unread} 未读` : "已读"}
        </span>
      </header>
      {events.length === 0 ? (
        <p className="alerts-mini__empty">还没有触发记录</p>
      ) : (
        <ul className="alerts-mini__list">
          {events.map((event) => (
            <li key={event.eventId} className="alerts-mini__item">
              <time>{new Date(event.triggerTimeMs).toLocaleTimeString("zh-CN", { hour12: false })}</time>
              <span>{event.triggerPrice}</span>
            </li>
          ))}
        </ul>
      )}
      <button type="button" className="ghost-button alerts-mini__more" onClick={onOpen}>
        查看全部
      </button>
    </section>
  );
}

/**
 * Professional view (B mode only): the same quote facts as a dense table.
 *
 * Every numeric column is the value the source published, formatted with the
 * instrument's own price scale. A missing field stays "—": the table never
 * substitutes a locally aggregated bar for a source-provided session value.
 */
function ProfessionalTable({
  rows,
  selectedId,
  onSelect,
}: {
  rows: { instrument: Instrument; quote: QuoteView | undefined }[];
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  return (
    <div className="pro" role="region" aria-label="专业视图报价表">
      <div className="pro__head">
        <span className="pro__name">品种</span>
        <span>最新</span>
        <span>涨跌</span>
        <span>买</span>
        <span>卖</span>
        <span>量</span>
      </div>
      <div className="pro__body">
        {rows.length === 0 ? (
          <div className="pro__empty">自选为空，专业视图没有可显示的品种</div>
        ) : (
          rows.map(({ instrument, quote }) => (
            <button
              key={instrument.instrumentId}
              type="button"
              className="pro__row"
              data-active={instrument.instrumentId === selectedId}
              onClick={() => onSelect(instrument.instrumentId)}
              title={`${instrument.displayName} · ${instrument.quoteUnit}`}
            >
              <span className="pro__name">
                <span className="pro__label">{instrument.displayName}</span>
                {showSymbol(instrument) && (
                  <span className="pro__code">{instrument.symbol}</span>
                )}
                <span
                  className="pro__unit"
                  title={`${instrument.quoteCurrency} / ${instrument.quoteUnit}`}
                >
                  {instrument.quoteCurrency}/{instrument.quoteUnit}
                </span>
              </span>
              <span className="pro__num pro__num--strong">{priceOrDash(quote?.price)}</span>
              <span className="pro__num">
                {quote?.changePct === null || quote?.changePct === undefined ? (
                  <span className="dim">—</span>
                ) : (
                  <Change value={quote.changePct} suffix="%" />
                )}
              </span>
              <span className="pro__num">{priceOrDash(quote?.bid)}</span>
              <span className="pro__num">{priceOrDash(quote?.ask)}</span>
              <span className="pro__num">{compactNumber(quote?.volume)}</span>
            </button>
          ))
        )}
      </div>
      <div className="pro__foot">
        <span>币种/单位按行标注，不同品种不共享同一单位</span>
        <span className="dim">开/高/低为来源快照当日值；来源未提供时显示 —</span>
      </div>
    </div>
  );
}

function FxCard() {
  const [spread, setSpread] = useState<FxSpread | null>(null);

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      try {
        const next = await api.fxSpread();
        if (!cancelled) setSpread(next);
      } catch {
        /* the card is optional; a failure must not break the detail view */
      }
    };
    void load();
    const timer = window.setInterval(load, 15_000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  return (
    <div className="fx-card">
      <h3 className="facts__title">在岸 / 离岸价差</h3>
      {spread ? (
        <>
          <div className="fx-card__row">
            <span>在岸 USD/CNY</span>
            <strong>{spread.onshorePrice ?? "—"}</strong>
          </div>
          <div className="fx-card__row">
            <span>离岸 USD/CNH</span>
            <strong>{spread.offshorePrice ?? "—"}</strong>
          </div>
          <div className="fx-card__row">
            <span>价差 CNH − CNY</span>
            <strong data-tone={spread.synchronized ? "ok" : "warn"}>{spread.spread ?? "—"}</strong>
          </div>
          <p className="fx-card__note" data-tone={spread.synchronized ? "ok" : "warn"}>
            {spread.synchronized
              ? "两侧报价时间差在允许窗口内，可视为同步价差"
              : "两侧报价时间不同步，仅展示两边报价"}
          </p>
        </>
      ) : (
        <p className="fx-card__note">正在读取…</p>
      )}
    </div>
  );
}



import { useEffect, useMemo, useState } from "react";
import { useApp, instrumentById } from "@/stores/app";
import { ageLabel, Change, EmptyHint, PriceText, StatusBadge } from "@/components/ui";
import { PriceChart } from "@/features/PriceChart";
import { api } from "@/services/api";
import { STATUS_LABEL, TIMEFRAMES, type FxSpread, type Instrument, type QuoteView } from "@/types";

function quoteFor(quotes: QuoteView[], id: string): QuoteView | undefined {
  return quotes.find((q) => q.instrumentId === id);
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
  const setSelected = useApp((s) => s.setSelected);
  const setMode = useApp((s) => s.setMode);

  const rows = watchlist
    .map((id) => ({ instrument: instrumentById(instruments, id), quote: quoteFor(quotes, id) }))
    .filter((row) => row.instrument);

  if (rows.length === 0) {
    return <EmptyHint>自选为空。在详情页把品种加入自选后，这里会显示实时报价。</EmptyHint>;
  }

  return (
    <div className="compact">
      <div className="compact__header">
        <span>品种</span>
        <span>最新价</span>
        <span>涨跌</span>
      </div>
      <div className="compact__list">
        {rows.map(({ instrument, quote }) => {
          const item = instrument as Instrument;
          return (
            <button
              key={item.instrumentId}
              type="button"
              className="compact__row"
              onClick={() => {
                setSelected(item.instrumentId);
                void setMode("B");
              }}
              title={`${item.displayName} · ${item.quoteUnit}`}
            >
              <span className="compact__name">
                <span className="compact__cn">{item.displayName}</span>
                {showSymbol(item) && <span className="compact__code">{item.symbol}</span>}
              </span>
              <span className="compact__price">
                {quote ? (
                  <PriceText quote={quote} scale={item.priceScale} />
                ) : (
                  <span className="dim">—</span>
                )}
              </span>
              <span className="compact__change">
                {quote ? (
                  <Change value={quote.changePct} suffix="%" />
                ) : (
                  <span className="dim">未采集</span>
                )}
                {quote ? <StatusBadge status={quote.dataStatus} /> : null}
              </span>
            </button>
          );
        })}
      </div>
      <div className="compact__foot">
        <span>来源：{sourceLabel(rows[0]?.instrument?.sourceId)}</span>
        <span className="dim">点击行进入详情</span>
      </div>
    </div>
  );
}

/** D — floating glass panel. */
export function GlassView() {
  const watchlist = useApp((s) => s.watchlist);
  const quotes = useApp((s) => s.quotes);
  const instruments = useApp((s) => s.instruments);
  const windowState = useApp((s) => s.windowState);
  const setOpacity = useApp((s) => s.setOpacity);
  const collector = useApp((s) => s.collector);

  const rows = watchlist
    .map((id) => ({ instrument: instrumentById(instruments, id), quote: quoteFor(quotes, id) }))
    .filter((row) => row.instrument);

  const opacity = Math.round((windowState?.backgroundOpacity ?? 0.85) * 100);

  return (
    <div className="glass">
      <div className="glass__list">
        {rows.length === 0 ? (
          <EmptyHint>自选为空</EmptyHint>
        ) : (
          rows.map(({ instrument, quote }) => {
            const item = instrument as Instrument;
            const percent = quote
              ? Math.max(-100, Math.min(100, Number(quote.changePct ?? 0) * 14))
              : 0;
            return (
              <div className="glass__row" key={item.instrumentId}>
                <span className="glass__name" title={`${item.displayName} · ${item.quoteUnit}`}>
                  <span>{item.displayName}</span>
                  {showSymbol(item) && <span className="glass__code">{item.symbol}</span>}
                </span>
                <span className="glass__bar" aria-hidden>
                  <i
                    data-tone={percent > 0 ? "up" : percent < 0 ? "down" : "flat"}
                    style={{ width: `${Math.abs(percent)}%` }}
                  />
                </span>
                <span className="glass__price">
                  {quote ? <PriceText quote={quote} scale={item.priceScale} /> : "—"}
                </span>
                <span className="glass__change">
                  {quote ? (
                    <Change value={quote.changePct} suffix="%" />
                  ) : (
                    <span className="dim">—</span>
                  )}
                </span>
              </div>
            );
          })
        )}
      </div>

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
  const setPanel = useApp((s) => s.setPanel);

  const instrument = useMemo(
    () => instruments.find((i) => i.instrumentId === selectedId) ?? instruments[0],
    [instruments, selectedId]
  );
  const quote = instrument ? quoteFor(quotes, instrument.instrumentId) : undefined;
  const inWatchlist = instrument ? watchlist.includes(instrument.instrumentId) : false;

  if (!instrument) {
    return <EmptyHint>没有可显示的品种</EmptyHint>;
  }

  return (
    <div className="detail">
      <aside className="detail__rail">
        <select
          className="detail__select"
          title={instrument.displayName}
          value={instrument.instrumentId}
          onChange={(event) => setSelected(event.target.value)}
        >
          {instruments.map((item) => (
            <option key={item.instrumentId} value={item.instrumentId}>
              {item.displayName}
              {item.availability !== "available" ? "（不可用）" : ""}
            </option>
          ))}
        </select>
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
          <button
            type="button"
            className="ghost-button"
            onClick={() => setPanel("backup")}
            title="导出与备份"
          >
            导出
          </button>
        </div>

        {instrument.availability === "available" ? (
          <PriceChart
            instrumentId={instrument.instrumentId}
            timeframe={timeframe}
            unit={instrument.quoteUnit}
            change={quote?.changePct ?? null}
            reference={quote?.referencePrice ?? null}
          />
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

        {(instrument.instrumentId === "usdcny" || instrument.instrumentId === "usdcnh") && <FxCard />}
      </aside>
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



import { useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "echarts/core";
import type { ECharts, EChartsCoreOption } from "echarts/core";
import { CandlestickChart, LineChart } from "echarts/charts";
import {
  AxisPointerComponent,
  GridComponent,
  MarkLineComponent,
  MarkPointComponent,
  TooltipComponent,
} from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import { api, errorText } from "@/services/api";
import type { Bar } from "@/types";

// Only the pieces this chart draws are registered; importing the full `echarts`
// bundle costs ~1.4 MB of JS for two series types.
echarts.use([
  LineChart,
  CandlestickChart,
  GridComponent,
  TooltipComponent,
  AxisPointerComponent,
  MarkLineComponent,
  MarkPointComponent,
  CanvasRenderer,
]);

interface Props {
  instrumentId: string;
  timeframe: string;
  unit: string;
  /** Change vs the reference price; decides the line colour (not first-vs-last). */
  change?: string | null;
  /** Previous close / settlement, drawn as a gold dashed rule. */
  reference?: string | null;
  /**
   * Second series on the same time axis. Used for the onshore/offshore FX pair:
   * two curves are only comparable when both come from the same local
   * observation window, so the chart asks for both instead of merging numbers.
   */
  overlay?: { instrumentId: string; label: string } | null;
}

const UP_DARK = "#f4543f";
const UP_LIGHT = "#c0392b";
const DOWN_DARK = "#35c496";
const DOWN_LIGHT = "#0e7a57";
const GOLD = "#d9b45e";

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

function formatClock(ms: number, withSeconds: boolean): string {
  const d = new Date(ms);
  const base = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  return withSeconds ? `${base}:${pad(d.getSeconds())}` : base;
}

function formatDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

/** One labelled horizontal rule (reference or day extent). */
interface Rule {
  yAxis: number;
  name: string;
  label: {
    formatter: string;
    position: "insideEndTop" | "insideEndBottom";
    color: string;
    fontSize: number;
    fontFamily: string;
    backgroundColor: string;
    padding: [number, number];
    borderRadius: number;
  };
  lineStyle: { color: string; type: "dashed" | [number, number]; width: number; opacity: number };
}

export function PriceChart({ instrumentId, timeframe, unit, change, reference, overlay }: Props) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const chartRef = useRef<ECharts | null>(null);
  const [bars, setBars] = useState<Bar[]>([]);
  const [overlayBars, setOverlayBars] = useState<Bar[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dark, setDark] = useState(
    () => window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true
  );

  useEffect(() => {
    const read = () =>
      document.documentElement.dataset.theme === "dark" ||
      (document.documentElement.dataset.theme !== "light" &&
        (window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true));
    setDark(read());
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = () => setDark(read());
    media.addEventListener("change", listener);
    const observer = new MutationObserver(listener);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      media.removeEventListener("change", listener);
      observer.disconnect();
    };
  }, []);

  useEffect(() => {
    if (!hostRef.current) return;
    const chart = echarts.init(hostRef.current, undefined, { renderer: "canvas" });
    chartRef.current = chart;
    const observer = new ResizeObserver(() => chart.resize());
    observer.observe(hostRef.current);
    const onResize = () => chart.resize();
    window.addEventListener("resize", onResize);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", onResize);
      chart.dispose();
      chartRef.current = null;
    };
  }, []);

  const load = async () => {
    setLoading(true);
    try {
      const [rows, overlayRows] = await Promise.all([
        api.bars(instrumentId, timeframe),
        overlay ? api.bars(overlay.instrumentId, timeframe) : Promise.resolve([]),
      ]);
      setBars(rows);
      setOverlayBars(overlayRows);
      setError(null);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      setLoading(true);
      try {
        const [rows, overlayRows] = await Promise.all([
          api.bars(instrumentId, timeframe),
          overlay ? api.bars(overlay.instrumentId, timeframe) : Promise.resolve([]),
        ]);
        if (!cancelled) {
          setBars(rows);
          setOverlayBars(overlayRows);
          setError(null);
        }
      } catch (err) {
        if (!cancelled) setError(errorText(err));
      } finally {
        if (!cancelled) setLoading(false);
      }
    };
    void run();
    const timer = window.setInterval(run, 30_000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [instrumentId, timeframe, overlay?.instrumentId]);

  const option = useMemo<EChartsCoreOption>(() => {
    const isLine = timeframe === "tick";
    const up = dark ? UP_DARK : UP_LIGHT;
    const down = dark ? DOWN_DARK : DOWN_LIGHT;
    const textColor = dark ? "#7b7468" : "#8a8070";
    const gridColor = dark ? "rgba(255,255,255,0.045)" : "rgba(60,48,30,0.06)";
    const extentColor = dark ? "rgba(255,255,255,0.18)" : "rgba(60,48,30,0.2)";
    const rising = Number(change ?? 0) >= 0;
    const seriesColor = rising ? up : down;

    const span = bars.length > 1 ? bars[bars.length - 1].timeMs - bars[0].timeMs : 0;
    const useSeconds = isLine && bars.length <= 240 && span < 6 * 3_600_000;
    const useDay = span >= 36 * 3_600_000;
    const labelFor = (value: string | number) => {
      const ms = Number(value);
      return useDay ? formatDay(ms) : formatClock(ms, useSeconds);
    };

    const baseAxis = {
      axisLabel: { color: textColor, fontSize: 9, hideOverlap: true },
      axisLine: { lineStyle: { color: gridColor } },
      axisTick: { show: false },
      splitLine: { show: false },
    } as const;

    // Axis precision follows the observed range: an FX pair moves in the fourth
    // decimal, and a fixed 2-decimal label printed every tick as "6.65".
    const priceSpan = bars.length
      ? Math.max(...bars.map((bar) => Number(bar.high))) -
        Math.min(...bars.map((bar) => Number(bar.low)))
      : 0;
    const priceDp = priceSpan < 0.02 ? 4 : priceSpan < 0.2 ? 3 : 2;

    const yAxis = {
      type: "value" as const,
      scale: true,
      axisLabel: {
        color: textColor,
        fontSize: 9,
        formatter: (value: number) => value.toFixed(priceDp),
      },
      splitLine: { lineStyle: { color: gridColor, type: "dashed" as const } },
      axisLine: { show: false },
      axisTick: { show: false },
    };

    const grid = { left: 48, right: 58, top: 16, bottom: 24 };
    const tooltip = {
      trigger: "axis" as const,
      backgroundColor: dark ? "rgba(15,17,20,0.94)" : "rgba(255,253,248,0.96)",
      borderColor: dark ? "rgba(217,180,94,0.28)" : "rgba(154,122,46,0.3)",
      textStyle: { color: dark ? "#f4efe4" : "#1c1914", fontSize: 10 },
      extraCssText: "backdrop-filter: blur(12px); border-radius: 8px;",
    };

    // Horizontal rules: the reference (gold, dashed) plus the session's own
    // high/low so the reader can see where the last price sits in the range.
    const rules: Rule[] = [];
    const refValue = reference ? Number(reference) : null;
    const mono = "Cascadia Mono, Consolas, monospace";
    // A plate behind the rule label keeps it readable where the price line
    // crosses it.
    const plate = dark ? "rgba(8,9,11,0.72)" : "rgba(255,253,248,0.82)";
    const labelBase = {
      fontSize: 9,
      fontFamily: mono,
      backgroundColor: plate,
      padding: [1, 3] as [number, number],
      borderRadius: 2,
    };
    if (refValue !== null && Number.isFinite(refValue) && refValue > 0) {
      rules.push({
        yAxis: refValue,
        name: "基准",
        label: {
          ...labelBase,
          formatter: `基准 ${refValue.toFixed(2)}`,
          position: "insideEndTop",
          color: GOLD,
        },
        lineStyle: { color: GOLD, type: "dashed", width: 1, opacity: 0.55 },
      });
    }

    const highs = bars.map((bar) => Number(bar.high)).filter((value) => Number.isFinite(value));
    const lows = bars.map((bar) => Number(bar.low)).filter((value) => Number.isFinite(value));
    const maxValue = highs.length ? Math.max(...highs) : null;
    const minValue = lows.length ? Math.min(...lows) : null;
    if (maxValue !== null && minValue !== null && maxValue > minValue) {
      rules.push({
        yAxis: maxValue,
        name: "最高",
        label: {
          ...labelBase,
          formatter: `最高 ${maxValue.toFixed(2)}`,
          position: "insideEndBottom",
          color: textColor,
        },
        lineStyle: { color: extentColor, type: [2, 4], width: 1, opacity: 0.7 },
      });
      rules.push({
        yAxis: minValue,
        name: "最低",
        label: {
          ...labelBase,
          formatter: `最低 ${minValue.toFixed(2)}`,
          position: "insideEndTop",
          color: textColor,
        },
        lineStyle: { color: extentColor, type: [2, 4], width: 1, opacity: 0.7 },
      });
    }

    const markLine = rules.length
      ? { silent: true, symbol: "none" as const, z: 6, data: rules }
      : undefined;

    if (isLine) {
      const points = bars.map((bar) => [bar.timeMs, Number(bar.close)]);
      const last = points.length ? (points[points.length - 1][1] as number) : 0;
      const overlayPoints = overlayBars.map((bar) => [bar.timeMs, Number(bar.close)]);
      const series: Record<string, unknown>[] = [
        {
          name: "本品种",
          type: "line",
          data: points,
          showSymbol: false,
          symbol: "circle",
          symbolSize: 3,
          lineStyle: { width: 1.5, color: seriesColor, shadowColor: seriesColor, shadowBlur: 8 },
          itemStyle: { color: seriesColor },
          areaStyle: overlay
            ? undefined
            : {
                color: {
                  type: "linear",
                  x: 0,
                  y: 0,
                  x2: 0,
                  y2: 1,
                  colorStops: [
                    { offset: 0, color: rising ? `${up}14` : `${down}14` },
                    { offset: 1, color: rising ? `${up}00` : `${down}00` },
                  ],
                },
              },
          markLine,
          endLabel: {
            show: points.length > 0,
            formatter: () => last.toFixed(priceDp),
            color: seriesColor,
            fontSize: 10,
            fontFamily: mono,
            distance: 6,
          },
        },
      ];
      if (overlay && overlayPoints.length > 0) {
        series.push({
          name: overlay.label,
          type: "line",
          data: overlayPoints,
          showSymbol: false,
          lineStyle: { width: 1.4, color: GOLD, type: "dashed" },
          itemStyle: { color: GOLD },
          // No area fill: two filled curves would muddy which one is which.
        });
      }
      return {
        animation: false,
        grid: { ...grid, top: overlay ? 30 : grid.top },
        legend: overlay
          ? {
              show: true,
              top: 3,
              right: 10,
              itemWidth: 10,
              itemHeight: 6,
              textStyle: { color: textColor, fontSize: 9 },
              data: ["本品种", overlay.label],
            }
          : undefined,
        tooltip: {
          ...tooltip,
          valueFormatter: (value: unknown) => `${Number(value).toFixed(4)} ${unit}`,
        },
        xAxis: {
          type: "time",
          ...baseAxis,
          axisLabel: { ...baseAxis.axisLabel, formatter: labelFor as never },
        },
        yAxis,
        series: series as never,
      };
    }

    const categories = bars.map((bar) => bar.timeMs);
    const ohlc = bars.map((bar) => [
      Number(bar.open),
      Number(bar.close),
      Number(bar.low),
      Number(bar.high),
    ]);
    return {
      animation: false,
      grid,
      tooltip: { ...tooltip, axisPointer: { type: "cross" } },
      xAxis: {
        type: "category",
        data: categories,
        ...baseAxis,
        axisLabel: { ...baseAxis.axisLabel, formatter: labelFor as never },
      },
      yAxis,
      series: [
        {
          type: "candlestick",
          data: ohlc,
          itemStyle: { color: up, color0: down, borderColor: up, borderColor0: down },
          markLine,
        },
      ],
    };
  }, [bars, dark, timeframe, unit, change, reference]);

  useEffect(() => {
    chartRef.current?.setOption(option, true);
  }, [option]);

  const thin = bars.length > 0 && bars.length < 4;

  return (
    <div className="chart">
      <div className="chart__canvas" ref={hostRef} />
      {bars.length === 0 && (
        <div className="chart__overlay">
          {loading ? (
            "正在读取本地聚合数据…"
          ) : error ? (
            <span className="chart__error">
              读取失败：{error}
              <button type="button" className="ghost-button" onClick={() => void load()}>
                重试
              </button>
            </span>
          ) : (
            "暂无本地聚合数据"
          )}
        </div>
      )}
      {thin && !loading && (
        <div className="chart__overlay chart__overlay--thin">
          数据积累中（{bars.length} 个点）——刚安装时曲线较短属于正常
        </div>
      )}
      <div className="chart__foot">
        <span>
          本地聚合（{timeframe === "tick" ? "分时" : timeframe}）· {bars.length} 点
        </span>
        <span>来源为本机采集记录，非交易所原生 K 线</span>
      </div>
    </div>
  );
}

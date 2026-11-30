import { useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "echarts";
import { api, errorText } from "@/services/api";
import type { Bar } from "@/types";

interface Props {
  instrumentId: string;
  timeframe: string;
  unit: string;
  /** Change vs the reference price; decides the line colour (not first-vs-last). */
  change?: string | null;
  /** Previous close / settlement, drawn as a gold dashed rule. */
  reference?: string | null;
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

export function PriceChart({ instrumentId, timeframe, unit, change, reference }: Props) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const chartRef = useRef<echarts.ECharts | null>(null);
  const [bars, setBars] = useState<Bar[]>([]);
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

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      setLoading(true);
      try {
        const rows = await api.bars(instrumentId, timeframe);
        if (!cancelled) {
          setBars(rows);
          setError(null);
        }
      } catch (err) {
        if (!cancelled) setError(errorText(err));
      } finally {
        if (!cancelled) setLoading(false);
      }
    };
    void load();
    const timer = window.setInterval(load, 30_000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [instrumentId, timeframe]);

  const option = useMemo<echarts.EChartsOption>(() => {
    const isLine = timeframe === "tick";
    const up = dark ? UP_DARK : UP_LIGHT;
    const down = dark ? DOWN_DARK : DOWN_LIGHT;
    const textColor = dark ? "#7b7468" : "#8a8070";
    const gridColor = dark ? "rgba(255,255,255,0.045)" : "rgba(60,48,30,0.06)";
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

    const yAxis = {
      type: "value" as const,
      scale: true,
      axisLabel: {
        color: textColor,
        fontSize: 9,
        formatter: (value: number) => value.toFixed(2),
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

    // Gold dashed reference rule (previous close / settlement).
    const refValue = reference ? Number(reference) : null;
    const refMark =
      refValue !== null && Number.isFinite(refValue) && refValue > 0
        ? {
            silent: true,
            symbol: "none" as const,
            label: {
              formatter: `基准 ${refValue.toFixed(2)}`,
              position: "insideEndTop" as const,
              color: GOLD,
              fontSize: 9,
              fontFamily: "Cascadia Mono, Consolas, monospace",
            },
            lineStyle: { color: GOLD, type: "dashed" as const, width: 1, opacity: 0.55 },
            data: [{ yAxis: refValue }],
          }
        : undefined;

    if (isLine) {
      const points = bars.map((bar) => [bar.timeMs, Number(bar.close)]);
      const last = points.length ? (points[points.length - 1][1] as number) : 0;
      return {
        animation: false,
        grid,
        tooltip: { ...tooltip, valueFormatter: (value) => `${Number(value).toFixed(4)} ${unit}` },
        xAxis: {
          type: "time",
          ...baseAxis,
          axisLabel: { ...baseAxis.axisLabel, formatter: labelFor as never },
        },
        yAxis,
        series: [
          {
            type: "line",
            data: points,
            showSymbol: false,
            symbol: "circle",
            symbolSize: 3,
            lineStyle: { width: 1.5, color: seriesColor, shadowColor: seriesColor, shadowBlur: 8 },
            itemStyle: { color: seriesColor },
            areaStyle: {
              color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [
                { offset: 0, color: rising ? `${up}14` : `${down}14` },
                { offset: 1, color: rising ? `${up}00` : `${down}00` },
              ]),
            },
            markLine: refMark,
            endLabel: {
              show: points.length > 0,
              formatter: () => last.toFixed(2),
              color: seriesColor,
              fontSize: 10,
              fontFamily: "Cascadia Mono, Consolas, monospace",
              distance: 6,
            },
          },
        ],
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
          markLine: refMark,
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
          {loading ? "正在读取本地聚合数据…" : error ? `读取失败：${error}` : "暂无本地聚合数据"}
        </div>
      )}
      {thin && !loading && (
        <div className="chart__overlay" style={{ inset: "auto 0 24px", justifyItems: "center" }}>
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


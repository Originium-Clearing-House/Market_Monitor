import { useEffect, useRef, useState, type ReactNode } from "react";
import type { DataStatus, QuoteView } from "@/types";
import { STATUS_LABEL, STATUS_TITLE } from "@/types";

export function StatusBadge({ status }: { status: DataStatus }) {
  return (
    <span className="status-badge" data-status={status} title={STATUS_TITLE[status]}>
      <i className="status-badge__dot" aria-hidden />
      {STATUS_LABEL[status]}
    </span>
  );
}

export function Change({
  value,
  suffix = "",
  showZero = false,
}: {
  value: string | null;
  suffix?: string;
  showZero?: boolean;
}) {
  if (value === null || value === undefined) {
    return <span className="change change--none">暂无基准</span>;
  }
  const numeric = Number(value);
  const tone = numeric > 0 ? "up" : numeric < 0 ? "down" : "flat";
  if (numeric === 0 && !showZero) {
    return <span className="change change--flat">0.00{suffix}</span>;
  }
  const sign = numeric > 0 ? "+" : "";
  return (
    <span className={`change change--${tone}`}>
      {sign}
      {value}
      {suffix}
    </span>
  );
}

/**
 * Flash a value when it changes. Keeps the previous value in a ref so the
 * animation only fires on a real move, not on every re-render.
 */
export function useFlash(value: string | null | undefined): "up" | "down" | null {
  const previous = useRef<string | null | undefined>(value);
  const [tone, setTone] = useState<"up" | "down" | null>(null);

  useEffect(() => {
    const prev = previous.current;
    previous.current = value;
    if (prev == null || value == null || prev === value) return;
    const before = Number(prev);
    const after = Number(value);
    if (!Number.isFinite(before) || !Number.isFinite(after) || before === after) return;
    setTone(after > before ? "up" : "down");
    const timer = window.setTimeout(() => setTone(null), 720);
    return () => window.clearTimeout(timer);
  }, [value]);

  return tone;
}

export function PriceText({ quote, scale = 2 }: { quote: QuoteView; scale?: number }) {
  const flash = useFlash(quote.price);
  const text = quote.price;
  const decimals = text.includes(".") ? text.split(".")[1].length : 0;
  const pad = Math.max(0, Math.min(scale, 6) - decimals);
  const className = [
    "price",
    flash === "up" ? "price--flash-up" : flash === "down" ? "price--flash-down" : "",
  ]
    .filter(Boolean)
    .join(" ");
  return <span className={className}>{text + (pad > 0 ? "0".repeat(pad) : "")}</span>;
}

export function ageLabel(ageMs: number): string {
  if (!Number.isFinite(ageMs) || ageMs < 0) return "—";
  const seconds = Math.round(ageMs / 1000);
  if (seconds < 60) return `${seconds} 秒前`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} 小时前`;
  return `${Math.round(hours / 24)} 天前`;
}

export function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      className="toggle"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      data-on={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span className="toggle__knob" />
    </button>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <label className="field">
      <span className="field__label">{label}</span>
      <span className="field__control">{children}</span>
      {hint ? <span className="field__hint">{hint}</span> : null}
    </label>
  );
}

export function Segmented<T extends string>({
  options,
  value,
  onChange,
}: {
  options: readonly { key: T; label: string }[];
  value: T;
  onChange: (next: T) => void;
}) {
  return (
    <div className="segmented" role="group">
      {options.map((option) => (
        <button
          key={option.key}
          type="button"
          className="segmented__item"
          data-active={option.key === value}
          onClick={() => onChange(option.key)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

export function EmptyHint({ children }: { children: ReactNode }) {
  return <div className="empty-hint">{children}</div>;
}

export function Section({
  title,
  extra,
  children,
}: {
  title: string;
  extra?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="section">
      <header className="section__head">
        <h3 className="section__title">{title}</h3>
        {extra}
      </header>
      <div className="section__body">{children}</div>
    </section>
  );
}

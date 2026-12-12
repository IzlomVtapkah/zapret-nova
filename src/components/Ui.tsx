import type { ReactNode } from "react";
import { Icon } from "./Icon";

export function Switch({
  on,
  onChange,
  label,
}: {
  on: boolean;
  onChange: (v: boolean) => void;
  label?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      className={`switch${on ? " on" : ""}`}
      onClick={() => onChange(!on)}
    />
  );
}

export function Spinner({ dark }: { dark?: boolean }) {
  return <span className={`spinner${dark ? " dark" : ""}`} />;
}

export function Pill({
  kind,
  children,
  mono,
  title,
}: {
  kind?: "ok" | "warn" | "err" | "accent";
  children: ReactNode;
  mono?: boolean;
  title?: string;
}) {
  return (
    <span title={title} className={`pill${kind ? ` ${kind}` : ""}${mono ? " mono" : ""}`}>
      {children}
    </span>
  );
}

export function CheckIcon({ level }: { level: "ok" | "warn" | "error" | "info" }) {
  const name =
    level === "ok" ? "check" : level === "warn" ? "alert" : level === "error" ? "x" : "info";
  return <Icon name={name} size={15} />;
}

export function formatUptime(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return `${m}:${String(s).padStart(2, "0")}`;
}
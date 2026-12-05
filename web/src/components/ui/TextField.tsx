import clsx from "clsx";
import {
  useId,
  useState,
  type InputHTMLAttributes,
  type ReactNode,
  type TextareaHTMLAttributes,
} from "react";

interface ShellProps {
  id: string;
  label: string;
  error?: string;
  hint?: ReactNode;
  /** Shows a live character counter (while focused or over the limit). */
  maxChars?: number;
  length: number;
  focused: boolean;
  trailing?: ReactNode;
  children: ReactNode;
}

/** The shared frame: label inside the box, counter top-right, message below. */
function FieldShell({ id, label, error, hint, maxChars, length, focused, trailing, children }: ShellProps) {
  const over = maxChars !== undefined && length > maxChars;
  const showCounter = maxChars !== undefined && (focused || over);
  return (
    <div>
      <div
        className={clsx(
          "relative rounded-lg border px-3 pt-6 pb-2 transition-colors",
          error || over ? "border-danger" : focused ? "border-accent ring-1 ring-accent" : "border-border",
        )}
      >
        <label
          htmlFor={id}
          className={clsx(
            "absolute top-2 left-3 text-xs font-medium",
            error || over ? "text-danger" : focused ? "text-accent" : "text-muted",
          )}
        >
          {label}
        </label>
        {showCounter && (
          <span
            aria-hidden
            className={clsx("absolute top-2 right-3 text-xs tabular-nums", over ? "text-danger" : "text-muted")}
          >
            {length} / {maxChars}
          </span>
        )}
        <div className="flex items-center gap-2">
          {children}
          {trailing}
        </div>
      </div>
      <div id={`${id}-message`} aria-live="polite" className="min-h-5 px-1 pt-1 text-sm">
        {error ? <span className="text-danger">{error}</span> : hint ? <span className="text-muted">{hint}</span> : null}
      </div>
    </div>
  );
}

const CONTROL = "w-full bg-transparent text-fg outline-none placeholder:text-muted/70";

/** Counts what users perceive as characters (so emoji count as one). */
export function charCount(value: string): number {
  return [...value].length;
}

interface TextFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "value"> {
  label: string;
  value: string;
  error?: string;
  hint?: ReactNode;
  maxChars?: number;
  trailing?: ReactNode;
}

export function TextField({ label, error, hint, maxChars, trailing, value, onFocus, onBlur, ...rest }: TextFieldProps) {
  const id = useId();
  const [focused, setFocused] = useState(false);
  return (
    <FieldShell
      id={id}
      label={label}
      error={error}
      hint={hint}
      maxChars={maxChars}
      length={charCount(value)}
      focused={focused}
      trailing={trailing}
    >
      <input
        id={id}
        value={value}
        aria-invalid={error ? true : undefined}
        aria-describedby={`${id}-message`}
        className={CONTROL}
        onFocus={(e) => {
          setFocused(true);
          onFocus?.(e);
        }}
        onBlur={(e) => {
          setFocused(false);
          onBlur?.(e);
        }}
        {...rest}
      />
    </FieldShell>
  );
}

interface TextAreaFieldProps extends Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value"> {
  label: string;
  value: string;
  error?: string;
  hint?: ReactNode;
  maxChars?: number;
}

export function TextAreaField({ label, error, hint, maxChars, value, onFocus, onBlur, ...rest }: TextAreaFieldProps) {
  const id = useId();
  const [focused, setFocused] = useState(false);
  return (
    <FieldShell
      id={id}
      label={label}
      error={error}
      hint={hint}
      maxChars={maxChars}
      length={charCount(value)}
      focused={focused}
    >
      <textarea
        id={id}
        value={value}
        rows={3}
        aria-invalid={error ? true : undefined}
        aria-describedby={`${id}-message`}
        className={clsx(CONTROL, "resize-none")}
        onFocus={(e) => {
          setFocused(true);
          onFocus?.(e);
        }}
        onBlur={(e) => {
          setFocused(false);
          onBlur?.(e);
        }}
        {...rest}
      />
    </FieldShell>
  );
}

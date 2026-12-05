import clsx from "clsx";
import { useId, type InputHTMLAttributes, type ReactNode, type TextareaHTMLAttributes } from "react";

/** Counts what people perceive as characters (an emoji counts as one). */
export function charCount(value: string): number {
  return [...value].length;
}

interface ShellProps {
  id: string;
  label: string;
  error?: string;
  hint?: ReactNode;
  maxChars?: number;
  length: number;
  children: ReactNode;
}

/** Label above, field, then one line for the error or hint. A counter sits right of the label. */
function FieldShell({ id, label, error, hint, maxChars, length, children }: ShellProps) {
  const over = maxChars !== undefined && length > maxChars;
  const nearLimit = maxChars !== undefined && length >= maxChars * 0.8;
  return (
    <div className="mb-5">
      <div className="mb-2 flex items-baseline justify-between gap-4">
        <label htmlFor={id} className="label">
          {label}
        </label>
        {maxChars !== undefined && (
          <span
            aria-hidden
            className={clsx("font-mono text-xs tnum", over ? "text-danger" : nearLimit ? "text-fg" : "text-faint")}
          >
            {length}/{maxChars}
          </span>
        )}
      </div>
      {children}
      {(error || hint) && (
        <p id={`${id}-message`} aria-live="polite" className="mt-2 text-sm">
          {error ? <span className="text-danger">{error}</span> : <span className="text-muted">{hint}</span>}
        </p>
      )}
    </div>
  );
}

const CONTROL = clsx(
  "block w-full rounded-sm border bg-elevated px-3.5 text-[16px] text-fg outline-none placeholder:text-faint",
  "transition-[border-color,box-shadow] duration-150 ease-out",
  "focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)] focus-visible:outline-none",
);

interface TextFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "value"> {
  label: string;
  value: string;
  error?: string;
  hint?: ReactNode;
  maxChars?: number;
  /** Content inside the field on the right (an icon, a show-password button). */
  trailing?: ReactNode;
}

export function TextField({ label, error, hint, maxChars, trailing, value, className, ...rest }: TextFieldProps) {
  const id = useId();
  const invalid = Boolean(error) || (maxChars !== undefined && charCount(value) > maxChars);
  return (
    <FieldShell id={id} label={label} error={error} hint={hint} maxChars={maxChars} length={charCount(value)}>
      <div className="relative">
        <input
          id={id}
          value={value}
          aria-invalid={invalid || undefined}
          aria-describedby={error || hint ? `${id}-message` : undefined}
          className={clsx(CONTROL, "h-12", trailing && "pr-12", invalid ? "border-danger" : "border-line-strong", className)}
          {...rest}
        />
        {trailing && <div className="absolute inset-y-0 right-1 flex items-center">{trailing}</div>}
      </div>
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

export function TextAreaField({ label, error, hint, maxChars, value, className, ...rest }: TextAreaFieldProps) {
  const id = useId();
  const invalid = Boolean(error) || (maxChars !== undefined && charCount(value) > maxChars);
  return (
    <FieldShell id={id} label={label} error={error} hint={hint} maxChars={maxChars} length={charCount(value)}>
      <textarea
        id={id}
        value={value}
        rows={3}
        aria-invalid={invalid || undefined}
        aria-describedby={error || hint ? `${id}-message` : undefined}
        className={clsx(CONTROL, "resize-none py-3 leading-normal", invalid ? "border-danger" : "border-line-strong", className)}
        {...rest}
      />
    </FieldShell>
  );
}

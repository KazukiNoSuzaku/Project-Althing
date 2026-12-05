import clsx from "clsx";
import { Eye, EyeOff } from "lucide-react";
import { useState, type InputHTMLAttributes } from "react";

import { TextField } from "../../components/ui/TextField";

interface PasswordFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "type"> {
  label?: string;
  value: string;
  error?: string;
  /** Show the strength meter (sign-up only). */
  showStrength?: boolean;
}

/** Password input with a show/hide toggle and an optional strength meter. */
export function PasswordField({ label = "Password", value, error, showStrength = false, ...rest }: PasswordFieldProps) {
  const [visible, setVisible] = useState(false);
  const strength = passwordStrength(value);

  const meter =
    showStrength && value && !error ? (
      <span className="flex items-center gap-3">
        <span className="flex flex-1 gap-1" aria-hidden>
          {[1, 2, 3, 4].map((i) => (
            <span
              key={i}
              className={clsx("h-[3px] flex-1 transition-colors duration-150", i <= strength.score ? strength.color : "bg-line")}
            />
          ))}
        </span>
        <span className="w-16 text-right text-[13px] font-medium text-fg">{strength.label}</span>
      </span>
    ) : showStrength ? (
      "At least 8 characters."
    ) : undefined;

  return (
    <TextField
      label={label}
      type={visible ? "text" : "password"}
      value={value}
      error={error}
      hint={meter}
      trailing={
        <button
          type="button"
          onClick={() => setVisible((v) => !v)}
          className="icon-btn size-10 text-muted hover:text-fg"
          aria-label={visible ? "Hide password" : "Show password"}
          aria-pressed={visible}
        >
          {visible ? <EyeOff className="size-[18px]" strokeWidth={1.8} /> : <Eye className="size-[18px]" strokeWidth={1.8} />}
        </button>
      }
      {...rest}
    />
  );
}

/** A rough, advisory strength score (the server enforces the actual rules). */
function passwordStrength(password: string): { score: number; label: string; color: string } {
  if (password.length < 8) return { score: 1, label: "Too short", color: "bg-danger" };

  let score = 1;
  if (password.length >= 12) score++;
  if (/[a-z]/.test(password) && /[A-Z]/.test(password)) score++;
  if (/\d/.test(password) || /[^A-Za-z0-9]/.test(password)) score++;

  const levels = [
    { label: "Weak", color: "bg-danger" },
    { label: "Fair", color: "bg-fg" },
    { label: "Good", color: "bg-fg" },
    { label: "Strong", color: "bg-repost" },
  ];
  return { score, ...(levels[score - 1] ?? levels[0]!) };
}

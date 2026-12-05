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

  return (
    <div>
      <TextField
        label={label}
        type={visible ? "text" : "password"}
        value={value}
        error={error}
        hint={showStrength && value ? undefined : showStrength ? "At least 8 characters." : undefined}
        trailing={
          <button
            type="button"
            onClick={() => setVisible((v) => !v)}
            className="-my-1 rounded-full p-1 text-muted hover:text-fg"
            aria-label={visible ? "Hide password" : "Show password"}
            aria-pressed={visible}
          >
            {visible ? <EyeOff className="size-5" /> : <Eye className="size-5" />}
          </button>
        }
        {...rest}
      />
      {showStrength && value && !error && (
        <div className="-mt-4 mb-1 flex items-center gap-3 px-1" aria-live="polite">
          <div className="flex flex-1 gap-1" aria-hidden>
            {[0, 1, 2, 3].map((i) => (
              <span
                key={i}
                className={clsx(
                  "h-1 flex-1 rounded-full transition-colors",
                  i < strength.score ? strength.color : "bg-skeleton",
                )}
              />
            ))}
          </div>
          <span className="w-14 text-right text-xs font-semibold text-muted">{strength.label}</span>
        </div>
      )}
    </div>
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
    { label: "Okay", color: "bg-amber-500" },
    { label: "Good", color: "bg-repost" },
    { label: "Strong", color: "bg-repost" },
  ];
  return { score, ...(levels[score - 1] ?? levels[0]!) };
}

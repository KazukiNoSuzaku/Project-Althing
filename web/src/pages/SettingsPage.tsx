import clsx from "clsx";
import { LogOut, Monitor, Moon, Sun } from "lucide-react";

import { PageHeader } from "../components/layout/PageHeader";
import { Button } from "../components/ui/Button";
import { useLogout, useMe } from "../features/auth/session";
import { useTheme, type ThemePreference } from "../theme/ThemeProvider";

const THEME_OPTIONS: { id: ThemePreference; label: string; icon: typeof Sun }[] = [
  { id: "light", label: "Light", icon: Sun },
  { id: "dark", label: "Dark", icon: Moon },
  { id: "system", label: "System", icon: Monitor },
];

export function SettingsPage() {
  const { preference, setPreference } = useTheme();
  const me = useMe();
  const logout = useLogout();

  return (
    <>
      <PageHeader title="Settings" />
      <section className="px-4 py-5">
        <h2 className="text-lg font-extrabold">Display</h2>
        <p className="mt-1 text-sm text-muted">Choose how Althing looks to you. “System” follows your device setting.</p>

        <div role="radiogroup" aria-label="Theme" className="mt-4 grid grid-cols-3 gap-3">
          {THEME_OPTIONS.map(({ id, label, icon: Icon }) => {
            const selected = preference === id;
            return (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={selected}
                onClick={() => setPreference(id)}
                className={clsx(
                  "flex flex-col items-center gap-2 rounded-card border-2 p-4 transition active:scale-[0.97]",
                  selected ? "border-accent bg-accent-soft" : "border-border hover:bg-surface-hover",
                )}
              >
                <Icon className="size-6" />
                <span className="font-semibold">{label}</span>
              </button>
            );
          })}
        </div>
      </section>

      <section className="border-t border-border px-4 py-5">
        <h2 className="text-lg font-extrabold">Account</h2>
        <dl className="mt-3 space-y-3">
          <div>
            <dt className="text-sm text-muted">Username</dt>
            <dd className="font-medium">@{me.profile.username}</dd>
          </div>
          <div>
            <dt className="text-sm text-muted">Email</dt>
            <dd className="font-medium">{me.email}</dd>
          </div>
        </dl>
        <Button variant="secondary" className="mt-5" onClick={() => logout.mutate()} loading={logout.isPending}>
          <LogOut className="size-4" />
          Log out
        </Button>
      </section>
    </>
  );
}

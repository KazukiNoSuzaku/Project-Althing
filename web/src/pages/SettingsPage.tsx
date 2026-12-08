import clsx from "clsx";

import { PageHeader } from "../components/layout/PageHeader";
import { Button } from "../components/ui/Button";
import { useLogout, useMe } from "../features/auth/session";
import { MutedAccounts, MutedWords } from "../features/safety/MutedSettings";
import { useTheme, type ThemePreference } from "../theme/ThemeProvider";

const THEME_OPTIONS: { id: ThemePreference; label: string }[] = [
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
  { id: "system", label: "Match device" },
];

export function SettingsPage() {
  const { preference, setPreference } = useTheme();
  const me = useMe();
  const logout = useLogout();

  return (
    <>
      <PageHeader title="Settings" />

      <Section title="Appearance" description="Match device follows your system's light or dark setting.">
        <div role="radiogroup" aria-label="Theme" className="grid grid-cols-3 rounded-sm border border-line-strong p-0.5">
          {THEME_OPTIONS.map(({ id, label }) => {
            const selected = preference === id;
            return (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={selected}
                onClick={() => setPreference(id)}
                className={clsx(
                  "h-10 rounded-[2px] text-[15px] transition-colors duration-150",
                  selected ? "bg-fg font-semibold text-bg" : "font-medium text-muted hover:bg-surface hover:text-fg",
                )}
              >
                {label}
              </button>
            );
          })}
        </div>
      </Section>

      <Section
        title="Muted words"
        description="Posts with these words or phrases won't appear in your feeds. Case doesn't matter; only whole words match."
      >
        <MutedWords />
      </Section>

      <Section title="Muted accounts" description="Their posts and notifications are hidden. They aren't told you muted them.">
        <MutedAccounts />
      </Section>

      <Section title="Account">
        <dl className="border-t border-line">
          <Row label="Username" value={`@${me.profile.username}`} />
          <Row label="Email" value={me.email} />
        </dl>
        <Button variant="secondary" className="mt-6" onClick={() => logout.mutate()} loading={logout.isPending}>
          Log out
        </Button>
      </Section>
    </>
  );
}

function Section({ title, description, children }: { title: string; description?: string; children: React.ReactNode }) {
  return (
    <section className="border-b border-line px-4 py-8 sm:px-6">
      <h2 className="text-[19px] font-semibold tracking-[-0.025em]">{title}</h2>
      {description && <p className="mt-1.5 text-[15px] text-muted">{description}</p>}
      <div className="mt-5">{children}</div>
    </section>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-6 border-b border-line py-3.5">
      <dt className="text-[15px] text-muted">{label}</dt>
      <dd className="truncate text-[15px] font-medium">{value}</dd>
    </div>
  );
}

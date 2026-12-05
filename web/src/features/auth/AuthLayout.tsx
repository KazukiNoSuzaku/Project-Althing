import type { ReactNode } from "react";

import { Logo } from "../../components/ui/Logo";

/** Split layout for login and sign-up: brand panel on wide screens, form on the right. */
export function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
  return (
    <div className="grid min-h-dvh lg:grid-cols-[1.1fr_1fr]">
      <aside className="relative hidden overflow-hidden bg-accent lg:flex lg:flex-col lg:justify-between lg:p-12">
        <div aria-hidden className="absolute -top-24 -right-24 size-96 rounded-full bg-accent-fg/10" />
        <div aria-hidden className="absolute -bottom-32 -left-16 size-[28rem] rounded-full bg-accent-fg/10" />
        <div className="relative flex items-center gap-3 text-accent-fg">
          <span className="grid size-10 place-items-center rounded-xl bg-accent-fg text-xl font-black text-accent">A</span>
          <span className="text-2xl font-extrabold tracking-tight">Althing</span>
        </div>
        <div className="relative max-w-md text-accent-fg">
          <p className="text-5xl leading-tight font-extrabold tracking-tight">Every voice gets a seat.</p>
          <p className="mt-4 text-lg opacity-85">
            Share what's on your mind, follow the people you care about, and join the conversation as it happens.
          </p>
        </div>
        <p className="relative text-sm text-accent-fg/70">A capstone project built with Rust.</p>
      </aside>

      <main className="flex items-center justify-center px-6 py-12">
        <div className="w-full max-w-sm">
          <Logo className="mb-8 size-10 lg:hidden" />
          <h1 className="text-3xl font-extrabold tracking-tight">{title}</h1>
          <p className="mt-2 mb-8 text-muted">{subtitle}</p>
          {children}
        </div>
      </main>
    </div>
  );
}

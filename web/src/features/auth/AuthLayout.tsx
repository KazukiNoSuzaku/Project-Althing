import type { ReactNode } from "react";

import { Mark, Wordmark } from "../../components/ui/Logo";

/**
 * Log-in and sign-up: an ink panel set on a visible 12-column grid on wide
 * screens, the form on paper beside it.
 */
export function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
  return (
    <div className="grid min-h-dvh lg:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)]">
      <aside
        className="relative hidden flex-col justify-between overflow-hidden bg-[#141413] p-12 text-[#edece8] lg:flex"
        style={{
          backgroundImage:
            "repeating-linear-gradient(90deg, rgb(237 236 232 / 0.06) 0 1px, transparent 1px calc(100% / 12))",
        }}
      >
        <span className="inline-flex items-center gap-2.5">
          <Mark />
          <span className="text-[19px] leading-none font-semibold tracking-[-0.03em]">Althing</span>
        </span>

        <div>
          <p className="max-w-[13ch] text-[clamp(48px,5.4vw,84px)] leading-[0.95] font-semibold tracking-[-0.045em]">
            Say it in public.
          </p>
          <p className="mt-8 max-w-[38ch] text-[17px] leading-relaxed text-[#a8a69f]">
            Post, reply and follow people. Everything you write is on the record, under your own name.
          </p>
        </div>

        <dl className="grid grid-cols-3 gap-6 border-t border-[rgb(237_236_232/0.14)] pt-5 font-mono text-[12px] text-[#a8a69f]">
          <div>
            <dt className="text-[#6a6863]">Server</dt>
            <dd className="mt-1">Rust, Axum</dd>
          </div>
          <div>
            <dt className="text-[#6a6863]">Storage</dt>
            <dd className="mt-1">SQLite</dd>
          </div>
          <div>
            <dt className="text-[#6a6863]">In the browser</dt>
            <dd className="mt-1">WebAssembly</dd>
          </div>
        </dl>
      </aside>

      <main className="flex flex-col px-6 py-8 sm:px-12">
        <Wordmark className="lg:hidden" />
        <div className="my-auto w-full max-w-[400px] py-12 lg:mx-auto">
          <h1 className="text-[34px] leading-[1.05] font-semibold tracking-[-0.035em]">{title}</h1>
          <p className="mt-3 mb-10 text-muted">{subtitle}</p>
          {children}
        </div>
      </main>
    </div>
  );
}

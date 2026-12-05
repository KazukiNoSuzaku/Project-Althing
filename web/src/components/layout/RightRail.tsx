import { Search } from "lucide-react";

/** Wide-screen column: search, then trends. Real data arrives with search (Phase 6). */
export function RightRail() {
  return (
    <aside aria-label="Discover" className="sticky top-0 hidden h-dvh w-[336px] shrink-0 flex-col px-6 pt-2 xl:flex">
      <div className="flex h-14 items-center">
        <label className="relative block w-full">
          <span className="sr-only">Search Althing</span>
          <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted" strokeWidth={1.8} />
          <input
            type="search"
            placeholder="Search"
            className="h-10 w-full rounded-sm border border-line bg-transparent pr-3 pl-9 text-[15px] outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-muted focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)] focus-visible:outline-none"
          />
        </label>
      </div>

      <section className="mt-4 border-t border-line pt-5">
        <h2 className="label text-muted">Trending</h2>
        <p className="mt-3 text-[15px] leading-relaxed text-muted">
          Topics people are posting about will be listed here.
        </p>
      </section>

      <footer className="mt-auto flex flex-wrap gap-x-4 gap-y-1 border-t border-line py-5 text-[13px] text-faint">
        <span>Althing</span>
        <span>Built with Rust and WebAssembly</span>
      </footer>
    </aside>
  );
}

import { useState, type FormEvent } from 'react'
import { Search } from 'lucide-react'

/** Centered CS.MONEY-style "Find your perfect skin" search block. */
export function LandingSearch({ onSearch }: { onSearch: (query: string) => void }) {
  const [query, setQuery] = useState('')
  const submit = (event: FormEvent) => {
    event.preventDefault()
    onSearch(query.trim())
  }
  return (
    <section id="find" className="scroll-mt-20 text-center">
      <h2 className="text-[26px] font-bold tracking-tight text-white md:text-[32px]">
        Find your perfect skin
      </h2>
      <form
        onSubmit={submit}
        className="mx-auto mt-4 flex max-w-[640px] flex-col gap-2 sm:flex-row"
        role="search"
        aria-label="Find skins"
      >
        <div className="relative flex h-11 flex-1 items-center rounded-[10px] border border-line bg-surface transition-colors focus-within:border-purple/60">
          <Search className="pointer-events-none absolute left-3.5 size-4 text-text3" aria-hidden />
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Find what to get…"
            aria-label="Find skins"
            className="h-full w-full bg-transparent pr-4 pl-10 text-sm text-text outline-none placeholder:text-text3 [&::-webkit-search-cancel-button]:hidden"
          />
        </div>
        <button
          type="submit"
          className="inline-flex h-11 shrink-0 items-center justify-center rounded-[10px] bg-gradient-to-b from-[#7560ec] to-[#6f58e6] px-7 text-sm font-semibold text-white transition-colors hover:from-[#7059e8] hover:to-[#6952df]"
        >
          Find skins
        </button>
      </form>
      <div className="mt-3 flex flex-wrap items-center justify-center gap-1.5 text-[11px]">
        {[
          { label: 'Knives', query: 'knife' },
          { label: 'Stickers', query: 'Sticker' },
          { label: 'Cases & Capsules', query: 'Case' },
          { label: 'Gloves', query: 'Gloves' },
        ].map((chip) => (
          <button
            key={chip.label}
            type="button"
            onClick={() => onSearch(chip.query)}
            className="rounded-full border border-line bg-surface/70 px-2.5 py-1 font-medium text-text2 transition-colors hover:border-purple/45 hover:text-white"
          >
            {chip.label}
          </button>
        ))}
      </div>
    </section>
  )
}

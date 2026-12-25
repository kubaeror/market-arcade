import { Link } from 'react-router-dom'
import { ArrowRight } from 'lucide-react'

import type { ActiveProfileSummary } from '../../../api/types'
import { InstantSellButton } from '../../../components/ui/InstantSellButton'

/** Compact CS.MONEY-style top bar for the public storefront landing. */
export function LandingHeader({
  active,
  onNav,
  onInstantSell,
  onChooseTrader,
  onPlayActive,
}: {
  active: ActiveProfileSummary | null
  onNav: (sectionId: string) => void
  onInstantSell: () => void
  onChooseTrader: () => void
  onPlayActive: () => void
}) {
  return (
    <header className="sticky top-0 z-40 border-b border-line bg-canvas/95 backdrop-blur-xl">
      <div className="mx-auto flex h-[60px] max-w-[1680px] items-center gap-3 px-4 lg:px-5">
        <Link to="/profiles" className="flex shrink-0 items-center gap-2">
          <span className="flex size-8 items-center justify-center rounded-card border border-purple/35 bg-raised">
            <img src="/vault-mark.svg" alt="" className="size-6.5" />
          </span>
          <span className="text-[17px] leading-none font-extrabold tracking-tight text-white">
            VAULT<span className="text-lavender-dim">730</span>
          </span>
        </Link>

        <nav aria-label="Landing navigation" className="ml-3 hidden items-center gap-1 sm:flex">
          <button
            type="button"
            onClick={() => onNav('deals')}
            className="rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-text2 transition-colors hover:text-white"
          >
            Deals
          </button>
          <button
            type="button"
            onClick={() => onNav('find')}
            className="rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-text2 transition-colors hover:text-white"
          >
            Market
          </button>
          <button
            type="button"
            onClick={() => onNav('profiles')}
            className="rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-text2 transition-colors hover:text-white"
          >
            Traders
          </button>
          <button
            type="button"
            onClick={() => onNav('faq')}
            className="rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-text2 transition-colors hover:text-white"
          >
            FAQ
          </button>
        </nav>

        <div className="ml-auto flex items-center gap-2">
          <InstantSellButton responsiveLabel onClick={onInstantSell} />

          {active ? (
            <button
              type="button"
              onClick={onPlayActive}
              className="inline-flex h-9 items-center gap-1.5 rounded-control gradient-primary px-3.5 text-xs font-semibold text-white shadow-[0_8px_20px_-12px_rgba(128,108,245,0.85)] transition-colors hover:brightness-110"
            >
              Play as {active.name}
              <ArrowRight className="size-3.5" aria-hidden />
            </button>
          ) : (
            <button
              type="button"
              onClick={onChooseTrader}
              className="inline-flex h-9 items-center gap-1.5 rounded-control gradient-primary px-3.5 text-xs font-semibold text-white shadow-[0_8px_20px_-12px_rgba(128,108,245,0.85)] transition-colors hover:brightness-110"
            >
              Choose trader
              <ArrowRight className="size-3.5" aria-hidden />
            </button>
          )}
        </div>
      </div>
    </header>
  )
}

import type { VaultOfferLevel } from '../../api/types'
import { formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'

export interface SellToVaultBidDepthProps {
  levels: VaultOfferLevel[]
  selectedBidOfferId: number | null
  selectedBidLevel: VaultOfferLevel | null
  submitting: boolean
  offerExpiresAtMs?: number
  onSelect: (offerId: number | null) => void
}

export function SellToVaultBidDepth({
  levels,
  selectedBidOfferId,
  selectedBidLevel,
  submitting,
  offerExpiresAtMs,
  onSelect,
}: SellToVaultBidDepthProps) {
  return (
    <section
      aria-label="VAULT730 buyback bid depth"
      data-testid="sell-bid-depth"
      className="rounded-card border border-line bg-bg/40 p-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-micro font-medium text-text2">
          Buyback bid depth{' '}
          <span className="font-normal text-text3">
            · {levels.length} level{levels.length === 1 ? '' : 's'}
            {offerExpiresAtMs != null ? ` · expires ${new Date(offerExpiresAtMs).toISOString().slice(11, 16)} UTC` : ''}
          </span>
        </p>
        {selectedBidOfferId != null && (
          <Button
            variant="ghost"
            size="xs"
            onClick={() => onSelect(null)}
          >
            Clear bid level
          </Button>
        )}
      </div>
      <div className="mt-2 flex flex-wrap gap-1.5">
        {levels.map((level) => {
          const selected = selectedBidOfferId === level.offer_id
          return (
            <button
              key={level.offer_id}
              type="button"
              disabled={submitting}
              onClick={() =>
                onSelect(selected ? null : level.offer_id)
              }
              aria-pressed={selected}
              aria-label={`Select buyback bid level ${level.level} from ${level.owner_label}: ${formatUsd(level.price_cents)} for up to ${level.qty} units`}
              data-testid="sell-bid-level"
              data-offer-id={level.offer_id}
              className={`num rounded-md border px-2 py-1 text-left text-micro transition-colors ${
                selected
                  ? 'border-lavender/60 bg-lavender/15 text-lavender'
                  : 'border-line bg-surface/60 text-text2 hover:border-lavender/40'
              }`}
            >
              <span className="block font-semibold text-text">
                {formatUsd(level.price_cents)}
              </span>
              <span className="block text-text3">
                ×{level.qty} · {level.owner_label} · {level.source}
              </span>
            </button>
          )
        })}
      </div>
      {selectedBidLevel && (
        <p className="mt-1.5 text-micro text-text3" data-testid="sell-bid-selected">
          Selected level {selectedBidLevel.level} · floor {formatUsd(selectedBidLevel.price_cents)}
        </p>
      )}
    </section>
  )
}

import type { GameCaseCard } from '../../api/games'
import { formatPercentBps, formatUsd } from '../../lib/format'

export interface GameEvCalculatorProps {
  card: GameCaseCard
  qty: number
}

/** Read-only server-number EV/RTP summary for the selected quantity. Only
 * quantity throughput is multiplied here; no odds or per-outcome math. */
export function GameEvCalculator({ card, qty }: GameEvCalculatorProps) {
  const referenceTotal = card.reference_ev_cents * qty
  const liveTotal = card.live_ev_cents * qty
  const totalCost = card.price_cents * qty

  return (
    <section
      aria-label="Read-only EV calculator"
      data-testid="game-ev-calculator"
      className="games-panel min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <div>
        <h2 className="font-display text-sm font-semibold text-text">EV &amp; RTP calculator</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Read-only summary from server prices and stored reference economics.
        </p>
      </div>
      <dl className="grid grid-cols-2 gap-2 text-xs">
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference EV</dt>
          <dd className="num mt-0.5 font-semibold text-text">
            {formatUsd(card.reference_ev_cents)}
            <span className="ml-1 text-[10px] font-normal text-text3">/ open</span>
          </dd>
        </div>
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Live EV</dt>
          <dd className="num mt-0.5 font-semibold text-text">
            {formatUsd(card.live_ev_cents)}
            <span className="ml-1 text-[10px] font-normal text-text3">/ open</span>
          </dd>
        </div>
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference RTP</dt>
          <dd className="num mt-0.5 font-semibold text-text">
            {formatPercentBps(card.reference_rtp_bps, { signed: false })}
          </dd>
        </div>
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Live RTP</dt>
          <dd className="num mt-0.5 font-semibold text-text">
            {formatPercentBps(card.live_rtp_bps, { signed: false })}
          </dd>
        </div>
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">
            Reference EV × {qty}
          </dt>
          <dd className="games-ev-total num mt-0.5 font-semibold text-lavender" data-testid="ev-reference-total">
            {formatUsd(referenceTotal)}
          </dd>
        </div>
        <div className="games-ev-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Live EV × {qty}</dt>
          <dd className="games-ev-total num mt-0.5 font-semibold text-lavender" data-testid="ev-live-total">
            {formatUsd(liveTotal)}
          </dd>
        </div>
      </dl>
      <div className="games-ev-note space-y-1 rounded-card border border-line/70 bg-bg/30 p-2.5 text-[10px] leading-relaxed text-text3">
        <p>
          Total cost for {qty} open{qty === 1 ? '' : 's'}:{' '}
          <span className="num text-text2">{formatUsd(totalCost)}</span>.
        </p>
        <p>
          FVM-estimated EV uses intrinsic server valuation; rough realization after VAULT buyback
          margins or Market fees is typically lower. Values are estimated, not guaranteed.
        </p>
        <p className="num break-all">Pricing source: {card.pricing_source}</p>
      </div>
    </section>
  )
}

import { Clock3, Sparkles } from 'lucide-react'

import type { GameProgressionView } from '../../api/games'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatCountdown, formatQty, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

export interface GamePassPanelProps {
  view: GameProgressionView
  worldTimeMs?: number
  onClaimTier: (tier: number) => void
  pendingTier?: number | null
  disabled?: boolean
}

/** Arcade Pass season XP/tier track with server-derived season countdown and
 * forfeit warning. Rewards are game-owned cosmetics only. */
export function GamePassPanel({
  view,
  worldTimeMs,
  onClaimTier,
  pendingTier = null,
  disabled = false,
}: GamePassPanelProps) {
  const liveNow = useWorldNow()
  const season = view.season
  const referenceNow =
    liveNow > 0
      ? liveNow
      : (worldTimeMs ?? season.ends_at_ms - season.remaining_ms)
  const remainingMs = Math.max(0, season.ends_at_ms - referenceNow)
  const forfeiting = view.forfeiting_unclaimed_tiers + view.forfeiting_unclaimed_missions > 0

  return (
    <section
      aria-labelledby="game-pass-heading"
      data-testid="game-pass-panel"
      className="min-w-0 space-y-4 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
            <Sparkles className="size-3.5" aria-hidden /> VAULT730 Arcade
          </p>
          <h2
            id="game-pass-heading"
            className="mt-1 font-display text-lg font-semibold text-text"
          >
            Arcade Pass
          </h2>
          <p className="mt-0.5 flex flex-wrap items-center gap-2 text-xs text-text2">
            <span className="font-semibold text-lavender">{season.name}</span>
            <Badge tone="outline">Season #{season.season_number + 1}</Badge>
            <span className="inline-flex items-center gap-1 text-[11px] text-text3">
              <Clock3 className="size-3.5 text-lavender-dim" aria-hidden />
              Ends in{' '}
              <span
                className="num font-semibold text-text"
                data-testid="pass-season-countdown"
              >
                {formatCountdown(remainingMs)}
              </span>
            </span>
            <span className="text-[10px] text-text3">
              Next: {humanizeKey(season.next_season_id)}
            </span>
          </p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-3 py-2 text-right">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Season XP</p>
          <p className="num text-base font-bold text-lavender">{formatQty(view.xp)} XP</p>
          <p className="text-[10px] text-text3">
            Tier {view.current_tier} of {view.tiers.length}
          </p>
        </div>
      </header>

      <p className="text-[11px] leading-relaxed text-text3">
        Arcade Pass rewards are cosmetic titles and badges only. XP is earned from game
        activity and does not affect odds, prices or returns.
      </p>

      <div
        role="status"
        data-testid="forfeit-warning"
        className={
          forfeiting
            ? 'rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-xs text-warn'
            : 'rounded-card border border-line bg-bg/40 px-3 py-2 text-xs text-text2'
        }
      >
        <p>{view.forfeit_warning || 'No unclaimed rewards are forfeiting at season rollover.'}</p>
        {forfeiting && (
          <p className="num mt-0.5 text-[10px]">
            {formatQty(view.forfeiting_unclaimed_tiers)} unlocked tiers ·{' '}
            {formatQty(view.forfeiting_unclaimed_missions)} completed missions forfeit
          </p>
        )}
      </div>

      <div className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-[11px] font-semibold tracking-wide text-lavender uppercase">
            Tier track
          </h3>
          <span className="text-[10px] text-text3">
            {formatQty(view.tiers.filter((tier) => tier.claimed).length)} claimed ·{' '}
            {formatQty(view.tiers.filter((tier) => tier.unlocked && !tier.claimed).length)} ready
          </span>
        </div>
        {view.tiers.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
            No Arcade Pass tiers are available for this season.
          </p>
        ) : (
          <ol
            aria-label="Arcade Pass tiers"
            className="grid gap-2 sm:grid-cols-2 xl:grid-cols-5"
          >
            {view.tiers.map((tier) => {
              const state = tier.claimed
                ? 'claimed'
                : tier.unlocked
                  ? 'unlocked'
                  : 'locked'
              const buttonDisabled = disabled || pendingTier != null
              return (
                <li
                  key={tier.tier}
                  data-testid={`pass-tier-${tier.tier}`}
                  data-state={state}
                  className={
                    state === 'claimed'
                      ? 'flex min-w-0 flex-col gap-1.5 rounded-card border border-profit/30 bg-profit/8 p-2.5'
                      : state === 'unlocked'
                        ? 'flex min-w-0 flex-col gap-1.5 rounded-card border border-lavender/35 bg-lavender/8 p-2.5'
                        : 'flex min-w-0 flex-col gap-1.5 rounded-card border border-line bg-bg/40 p-2.5'
                  }
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="num text-[11px] font-bold text-text">
                      Tier {tier.tier}
                    </span>
                    <span className="num text-[10px] text-text3">
                      {formatQty(tier.xp_required)} XP
                    </span>
                  </div>
                  <p className="min-w-0 text-xs font-medium leading-snug text-text">
                    {tier.title_name}
                  </p>
                  <div className="mt-auto flex items-center justify-between gap-2">
                    {tier.claimed ? (
                      <Badge tone="profit">Claimed</Badge>
                    ) : tier.unlocked ? (
                      <Button
                        variant="primary"
                        size="xs"
                        disabled={buttonDisabled}
                        onClick={() => onClaimTier(tier.tier)}
                      >
                        Claim tier {tier.tier}
                      </Button>
                    ) : (
                      <Badge tone="outline">Locked</Badge>
                    )}
                  </div>
                </li>
              )
            })}
          </ol>
        )}
      </div>
    </section>
  )
}

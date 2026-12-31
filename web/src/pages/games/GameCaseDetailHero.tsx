import type { CSSProperties } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, Gamepad2, Star } from 'lucide-react'

import {
  gameFamilyLabel,
  gamePoolLabel,
  gameRarityLabel,
} from '../../lib/gameFilters'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import type { useGameCaseDetailPage } from './useGameCaseDetailPage'

type PageState = ReturnType<typeof useGameCaseDetailPage>

export function GameCaseDetailHero({
  card,
  accent,
  lockLabel,
  isFavorite,
  showFavorite,
  favoritePending,
  onToggleFavorite,
}: {
  card: NonNullable<PageState['card']>
  accent: string
  lockLabel: string | null
  isFavorite: boolean
  showFavorite: boolean
  favoritePending: boolean
  onToggleFavorite: () => void
}) {
  return (
    <>
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
        <Link to="/games" className="inline-flex items-center gap-1 text-text2 hover:text-game-cyan">
          <ArrowLeft className="size-3.5" aria-hidden /> Games
        </Link>
        <span aria-hidden>·</span>
        <Link to="/games/cases" className="text-text2 hover:text-game-cyan">
          Cases
        </Link>
        <span aria-hidden>·</span>
        <span className="truncate text-text2">{card.name}</span>
      </nav>

      <section
        data-testid="game-case-detail-card"
        data-case-id={card.id}
        className="games-card games-card-accent games-panel-glow relative min-w-0 overflow-hidden rounded-panel border border-line-strong bg-surface p-4 shadow-card lg:p-5"
        style={{ '--games-accent': accent } as CSSProperties}
      >
        <div className="relative z-[2] flex flex-col gap-4 lg:flex-row lg:items-start lg:justify-between">
          <div className="min-w-0 max-w-3xl">
            <div className="flex flex-wrap items-center gap-2.5">
              <span
                className="games-art-stage flex size-11 items-center justify-center rounded-xl border border-white/10 bg-black/25"
                style={{ color: accent }}
              >
                <Gamepad2 className="size-5" aria-hidden />
              </span>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h1 className="games-title text-2xl font-extrabold tracking-tight sm:text-3xl">
                    {card.name}
                  </h1>
                  {showFavorite && (
                    <button
                      type="button"
                      data-testid="game-detail-favorite"
                      aria-pressed={isFavorite}
                      aria-label={
                        isFavorite
                          ? `Remove ${card.name} from favorites`
                          : `Add ${card.name} to favorites`
                      }
                      disabled={favoritePending}
                      onClick={onToggleFavorite}
                      className={`flex size-8 items-center justify-center rounded-lg border transition-all disabled:opacity-50 ${
                        isFavorite
                          ? 'border-game-gold/60 bg-game-gold/10 text-game-gold shadow-[0_0_16px_-4px_rgba(255,209,102,0.7)]'
                          : 'border-game-line bg-game-bg/45 text-text2 hover:border-game-gold/55 hover:text-game-gold'
                      }`}
                    >
                      <Star className="size-4" fill={isFavorite ? 'currentColor' : 'none'} aria-hidden />
                    </button>
                  )}
                </div>
                <p className="num text-[11px] text-text3">{card.id}</p>
              </div>
            </div>
            <p className="mt-3 text-xs leading-relaxed text-text2">{card.description}</p>
            <div className="mt-3 flex flex-wrap items-center gap-1.5">
              <Badge tone="info" data-tone="info" className="games-chip">
                {gameRarityLabel(card.rarity)}
              </Badge>
              <Badge tone="outline" data-tone="outline" className="games-chip">
                {gameFamilyLabel(card.family)}
              </Badge>
              <Badge tone="neutral" data-tone="outline" className="games-chip">
                {gamePoolLabel(card.pool_type)}
              </Badge>
              <Badge tone="lavender" mono data-tone="lavender" className="games-chip">
                Top {formatPercentBps(card.top_chance_bps, { signed: false })}
              </Badge>
              {card.season_id && (
                <Badge tone="info" data-tone="info" className="games-chip">
                  Season: {card.season_id}
                </Badge>
              )}
              {card.event_tag && (
                <Badge tone="warn" data-tone="warn" className="games-chip">
                  Event: {card.event_tag}
                </Badge>
              )}
              {card.available ? (
                <Badge tone="profit" data-tone="profit" className="games-chip">
                  Available
                </Badge>
              ) : (
                <Badge tone="warn" data-tone="warn" className="games-chip">
                  {lockLabel || 'Unavailable'}
                </Badge>
              )}
            </div>
            {card.tags.length > 0 && (
              <p className="mt-2 text-[10px] text-text3">Tags: {card.tags.join(' · ')}</p>
            )}
          </div>

          <dl className="grid w-full max-w-xl shrink-0 grid-cols-2 gap-2 text-xs sm:grid-cols-3">
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Price per open</dt>
              <dd className="num mt-0.5 text-base font-bold text-game-cyan">
                {formatUsd(card.price_cents)}
              </dd>
            </div>
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference EV / RTP</dt>
              <dd className="num mt-0.5 font-semibold text-text2">
                {formatUsd(card.reference_ev_cents)} ·{' '}
                {formatPercentBps(card.reference_rtp_bps, { signed: false })}
              </dd>
            </div>
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Live EV / RTP</dt>
              <dd className="num mt-0.5 font-semibold text-game-cyan">
                {formatUsd(card.live_ev_cents)} ·{' '}
                {formatPercentBps(card.live_rtp_bps, { signed: false })}
              </dd>
            </div>
          </dl>
        </div>
      </section>
    </>
  )
}

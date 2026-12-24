import { Link } from 'react-router-dom'
import { Gamepad2, Lock, Star } from 'lucide-react'

import type { GameCaseCard as GameCaseCardModel } from '../../api/games'
import {
  gameFamilyLabel,
  gamePoolLabel,
  gameRarityLabel,
  gameUnavailableReasonLabel,
} from '../../lib/gameFilters'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'

export interface GameCaseCardProps {
  card: GameCaseCardModel
  favorite?: boolean
  favoritePending?: boolean
  onToggleFavorite?: () => void
  layout?: 'grid' | 'list'
  heroImage?: string | null
}

/** Public case card with server-derived badges/availability and a
 * client-merged favorite marker (never part of the cached overview payload). */
export function GameCaseCard({
  card,
  favorite = false,
  favoritePending = false,
  onToggleFavorite,
  layout = 'grid',
  heroImage,
}: GameCaseCardProps) {
  const accent = card.theme.accent || '#806cf5'
  const lockLabel = gameUnavailableReasonLabel(card.unavailable_reason)
  const favoriteControl = onToggleFavorite ? (
    <button
      type="button"
      data-testid="game-case-favorite"
      aria-label={
        favorite ? `Remove ${card.name} from favorites` : `Add ${card.name} to favorites`
      }
      aria-pressed={favorite}
      disabled={favoritePending}
      onClick={(event) => {
        event.preventDefault()
        event.stopPropagation()
        onToggleFavorite()
      }}
      className={cn(
        'flex size-7 items-center justify-center rounded-md border bg-canvas/85 transition-colors disabled:opacity-50',
        favorite
          ? 'border-warn/55 text-warn'
          : 'border-line text-text2 hover:border-warn/50 hover:text-warn',
      )}
    >
      <Star className="size-3.5" fill={favorite ? 'currentColor' : 'none'} aria-hidden />
    </button>
  ) : favorite ? (
    <span
      data-testid="game-case-favorite"
      aria-label="Favorite case"
      title="Favorite case"
      className="flex size-7 items-center justify-center rounded-md border border-warn/55 bg-canvas/85 text-warn"
    >
      <Star className="size-3.5" fill="currentColor" aria-hidden />
    </span>
  ) : null

  return (
    <article
      data-testid="game-case-card"
      data-case-id={card.id}
      data-family={card.family}
      data-rarity={card.rarity}
      data-pool-type={card.pool_type}
      data-available={card.available ? 'true' : 'false'}
      data-favorite={favorite ? 'true' : 'false'}
      data-layout={layout}
      className={cn(
        'group relative flex min-w-0 flex-col overflow-hidden rounded-panel border border-line bg-surface p-3 shadow-card transition-colors hover:border-lavender-dim/55',
        layout === 'list' && 'sm:flex-row sm:items-stretch sm:gap-4',
        !card.available && 'opacity-80',
      )}
    >
      <Link
        to={`/games/cases/${encodeURIComponent(card.id)}`}
        aria-label={`${card.name} case details`}
        className={cn(
          'flex min-w-0 flex-1 outline-none',
          layout === 'list' ? 'gap-3' : 'flex-col',
        )}
      >
        <div
          className={cn(
            'relative flex shrink-0 items-center justify-center overflow-hidden rounded-card border border-line/70',
            layout === 'list' ? 'h-24 w-24 sm:h-28 sm:w-32' : 'aspect-[16/10] w-full',
          )}
          style={{
            background: `radial-gradient(100% 100% at 50% 20%, ${accent}33, #15131c 78%)`,
          }}
        >
          {heroImage ? (
            <img
              src={`/images/${encodeURIComponent(heroImage)}`}
              alt=""
              loading="lazy"
              decoding="async"
              className="max-h-[82%] max-w-[82%] object-contain drop-shadow-[0_10px_16px_rgba(0,0,0,0.5)] transition-transform duration-300 group-hover:scale-105"
            />
          ) : (
            <span
              className="flex size-14 items-center justify-center rounded-2xl border border-white/10 bg-black/25 font-display text-lg font-bold tracking-tight"
              style={{ color: accent }}
              aria-hidden
            >
              <Gamepad2 className="size-7" />
            </span>
          )}
          {card.season_id && (
            <span className="absolute top-2 left-2 rounded-full border border-white/15 bg-black/55 px-2 py-0.5 text-[10px] font-medium text-text2 capitalize">
              {card.season_id}
            </span>
          )}
        </div>

        <div className="min-w-0 flex-1 pt-2.5 sm:pt-0">
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <h3 className="line-clamp-2 font-display text-sm leading-snug font-semibold text-text">
                {card.name}
              </h3>
              <p className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-text3">
                {card.description}
              </p>
            </div>
            <div className="relative z-10 shrink-0">{favoriteControl}</div>
          </div>

          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender-dim">{gameRarityLabel(card.rarity)}</Badge>
            <Badge tone="outline">{gameFamilyLabel(card.family)}</Badge>
            <Badge tone="neutral">{gamePoolLabel(card.pool_type)}</Badge>
            <Badge tone="lavender" mono>
              <span>Top</span>{' '}
              <span>{formatPercentBps(card.top_chance_bps, { signed: false })}</span>
            </Badge>
            {card.event_tag && (
              <Badge tone="warn" className="max-w-full truncate normal-case">
                Event: {card.event_tag}
              </Badge>
            )}
          </div>

          <div className="mt-3 flex flex-wrap items-end justify-between gap-2">
            <div>
              <p className="num text-lg leading-none font-bold text-text">
                {formatUsd(card.price_cents)}
              </p>
              <p className="mt-1 text-[10px] tracking-wide text-text3 uppercase">
                <span>Reference EV</span>{' '}
                <span className="num">{formatUsd(card.reference_ev_cents)}</span>
              </p>
              <p className="text-[10px] text-text3">
                Live EV <span className="num">{formatUsd(card.live_ev_cents)}</span> ·{' '}
                <span className="num">
                  {formatPercentBps(card.reference_rtp_bps, { signed: false })} RTP
                </span>
              </p>
            </div>
            <div className="text-right">
              {card.available ? (
                <Badge tone="profit">Available</Badge>
              ) : (
                <Badge tone="warn" className="whitespace-normal">
                  <Lock className="size-3 shrink-0" aria-hidden /> {lockLabel}
                </Badge>
              )}
              <p className="mt-1 text-[10px] text-text3">{card.drop_count} drops</p>
            </div>
          </div>
        </div>
      </Link>
    </article>
  )
}

/** Presentation-only Case of the Day spotlight using unchanged server price
 * and odds/EV/RTP values (never a discount). */
export function GameCaseSpotlight({ card }: { card: GameCaseCardModel }) {
  const accent = card.theme.accent || '#806cf5'
  return (
    <section
      data-testid="case-of-day"
      data-case-id={card.id}
      aria-label="Case of the Day"
      className="relative min-w-0 overflow-hidden rounded-panel border border-line-strong bg-surface p-4 shadow-card"
      style={{
        background: `radial-gradient(110% 130% at 0% 0%, ${accent}2e, transparent 62%), #282633`,
      }}
    >
      <div className="flex min-w-0 flex-col gap-4 sm:flex-row sm:items-center">
        <div
          className="flex size-20 shrink-0 items-center justify-center rounded-2xl border border-white/10"
          style={{
            background: `radial-gradient(100% 100% at 50% 30%, ${accent}44, #15131c 80%)`,
          }}
        >
          <Gamepad2 className="size-10" style={{ color: accent }} aria-hidden />
        </div>
        <div className="min-w-0 flex-1">
          <p className="text-[10px] font-semibold tracking-[0.14em] text-lavender uppercase">
            Case of the Day
          </p>
          <h2 className="mt-1 font-display text-xl font-bold tracking-tight text-white">
            {card.name}
          </h2>
          <p className="mt-1 line-clamp-2 text-xs text-text2">{card.description}</p>
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender-dim">{gameRarityLabel(card.rarity)}</Badge>
            <Badge tone="outline">{gameFamilyLabel(card.family)}</Badge>
            <Badge tone="neutral">{gamePoolLabel(card.pool_type)}</Badge>
            <Badge tone="lavender" mono>
              <span>Top</span>{' '}
              <span>{formatPercentBps(card.top_chance_bps, { signed: false })}</span>
            </Badge>
          </div>
          <dl className="mt-3 grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Price</dt>
              <dd className="num font-bold text-text">{formatUsd(card.price_cents)}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference EV</dt>
              <dd className="num font-semibold text-text2">
                {formatUsd(card.reference_ev_cents)}
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Live EV</dt>
              <dd className="num font-semibold text-text2">{formatUsd(card.live_ev_cents)}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">RTP (ref / live)</dt>
              <dd className="num font-semibold text-text2">
                {formatPercentBps(card.reference_rtp_bps, { signed: false })} /{' '}
                {formatPercentBps(card.live_rtp_bps, { signed: false })}
              </dd>
            </div>
          </dl>
        </div>
        <Link
          to={`/games/cases/${encodeURIComponent(card.id)}`}
          className="inline-flex h-10 shrink-0 items-center justify-center rounded-control bg-gradient-to-b from-[#7560ec] to-[#6f58e6] px-4 font-display text-sm font-semibold text-white transition-all hover:brightness-110"
        >
          Open case page
        </Link>
      </div>
    </section>
  )
}

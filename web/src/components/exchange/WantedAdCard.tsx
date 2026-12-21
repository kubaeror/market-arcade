import { useEffect, useState } from 'react'
import { CheckCircle2, Clock3, Coins, Sparkles, Users } from 'lucide-react'

import type { Contact, WantedAdView } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatCountdown, formatUsd, humanizeKey } from '../../lib/format'
import {
  formatWantedCriteria,
  wantedMatchesLabel,
  wantedPosterLabel,
  wantedProgressPct,
  wantedStatusTone,
} from '../../lib/wanted'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ProgressBar } from '../ui/ProgressBar'

function countdownLabel(expiresAtMs: number, nowMs: number): string {
  if (expiresAtMs <= nowMs) {
    return 'Expired'
  }
  return formatCountdown(expiresAtMs - nowMs)
}

export interface WantedAdCardProps {
  ad: WantedAdView
  profileId: string
  contacts: Contact[]
  nowMs: number
  busy?: boolean
  onFulfill: (ad: WantedAdView) => void
  onCancel: (ad: WantedAdView) => void
}

export function WantedAdCard({
  ad,
  profileId,
  contacts,
  nowMs,
  busy = false,
  onFulfill,
  onCancel,
}: WantedAdCardProps) {
  const [clock, setClock] = useState(nowMs)
  useEffect(() => {
    setClock(nowMs)
  }, [nowMs])

  const rawPoster = ad.poster_id.replace(/^(contact_|bot_)/, '')
  const contact = contacts.find((item) => item.id === rawPoster || item.id === ad.poster_id)
  const posterName = contact
    ? contact.name
    : ad.poster_profile_id === profileId
      ? 'Your ad'
      : ad.poster_profile_id
        ? `Profile ${ad.poster_profile_id}`
        : wantedPosterLabel(ad)
            .replace(/_/g, ' ')
            .replace(/\b\w/g, (letter) => letter.toUpperCase())
  const initials = contact?.avatar.initials ?? posterName.slice(0, 2).toUpperCase()
  const isMine = ad.poster_profile_id === profileId || ad.poster_id === profileId
  const open = ad.status === 'open' && ad.expires_at_ms > clock
  const chips = formatWantedCriteria(ad.criteria)
  const progress = wantedProgressPct(ad)
  const canFulfill = ad.for_you || ad.match_units > 0

  return (
    <Card className="flex flex-col gap-3" data-testid="wanted-ad-card">
      <header className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-start gap-2.5">
          {contact ? (
            <Avatar initials={contact.avatar.initials} color={contact.avatar.color} accent={contact.avatar.accent} size="sm" />
          ) : (
            <Avatar initials={initials || 'WA'} color="#27506e" accent="#b7a7ff" size="sm" />
          )}
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <p className="truncate font-display text-xs font-semibold text-text">{posterName}</p>
              {isMine && <Badge tone="lavender">Your ad</Badge>}
              <Badge tone="outline">{humanizeKey(ad.poster_kind)}</Badge>
            </div>
            <p className="mt-0.5 truncate text-[11px] text-text2">
              {ad.title || 'Wanted: matching items'}
            </p>
          </div>
        </div>
        <Badge tone={wantedStatusTone(ad.status)}>{humanizeKey(ad.status)}</Badge>
      </header>

      <div className="flex flex-wrap gap-1.5">
        {chips.map((chip) => (
          <Badge key={chip} tone="neutral" className="border-white/10 bg-white/4 font-normal">
            {chip}
          </Badge>
        ))}
      </div>

      <div className="grid grid-cols-2 gap-2 text-[11px]">
        <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Price per unit</p>
          <p className="num mt-0.5 text-sm font-semibold text-lavender">{formatUsd(ad.price_per_unit_cents)}</p>
        </div>
        <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
          <p className="flex items-center gap-1 text-[9px] tracking-wide text-text3 uppercase">
            <Clock3 className="size-2.5" aria-hidden /> Expires in
          </p>
          <p className={cn('num mt-0.5 text-sm font-semibold', open ? 'text-text' : 'text-text3')}>
            {ad.status === 'open' ? countdownLabel(ad.expires_at_ms, clock) : humanizeKey(ad.status)}
          </p>
        </div>
      </div>

      <div className="space-y-1.5">
        <div className="flex items-center justify-between text-[11px]">
          <span className="text-text3">
            Filled <span className="num text-text2">{ad.filled_units}</span> /{' '}
            <span className="num text-text2">{ad.quantity}</span> · {ad.remaining} open
          </span>
          <span className="num text-text3">{progress}%</span>
        </div>
        <ProgressBar value={progress} tone={progress >= 100 ? 'profit' : 'lavender'} />
      </div>

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-text3">
        <span className="inline-flex items-center gap-1">
          <Coins className="size-3" aria-hidden />
          Escrow <span className="num text-text2">{formatUsd(ad.escrow_remaining_cents)}</span>
        </span>
        <span>{ad.partial_fill ? 'Partial fills allowed' : 'Full fill only'}</span>
        {ad.fills.length > 0 && (
          <span>
            {ad.fills.length} fill{ad.fills.length === 1 ? '' : 's'} recorded
          </span>
        )}
      </div>

      <div
        className={cn(
          'flex items-start gap-2 rounded-control border px-2.5 py-2 text-[11px] leading-relaxed',
          canFulfill && !isMine && open
            ? 'border-lavender-dim/25 bg-lavender-dim/6 text-lavender-dim'
            : 'border-line bg-bg/40 text-text3',
        )}
      >
        {canFulfill && !isMine ? (
          <Sparkles className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        ) : (
          <Users className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        )}
        <span>
          {isMine
            ? 'Track fills here or cancel the ad to release the remaining escrow.'
            : canFulfill
              ? `${wantedMatchesLabel(ad)} · ${ad.match_units} matching unit${ad.match_units === 1 ? '' : 's'} in inventory`
              : 'No matching inventory — check the criteria or watch the board for better floats.'}
        </span>
      </div>

      {isMine ? (
        open ? (
          <footer className="flex justify-end gap-2 border-t border-line pt-3">
            <Button variant="danger" size="sm" disabled={busy} onClick={() => onCancel(ad)}>
              Cancel ad
            </Button>
          </footer>
        ) : (
          <p className="flex items-center gap-1.5 border-t border-line pt-3 text-[11px] text-text3">
            <CheckCircle2 className="size-3.5" aria-hidden />
            {ad.status === 'filled'
              ? 'Fully filled — escrow paid out to sellers.'
              : ad.status === 'expired'
                ? 'Expired — remaining escrow refunded to your Vault Balance.'
                : 'Cancelled — remaining escrow returned to your Vault Balance.'}
          </p>
        )
      ) : (
        open && (
          <footer className="flex justify-end border-t border-line pt-3">
            <Button
              variant={canFulfill ? 'primary' : 'secondary'}
              size="sm"
              disabled={busy}
              onClick={() => onFulfill(ad)}
            >
              {canFulfill ? 'Fulfill' : 'View matches'}
            </Button>
          </footer>
        )
      )}
    </Card>
  )
}

import { Eye, Swords } from 'lucide-react'

import type { RivalView } from '../../../api/types'
import {
  capitalConditionLabel,
  capitalConditionTone,
  rivalryLabelTone,
} from '../../../lib/league'
import { formatUsd } from '../../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../../lib/itemNames'
import { Avatar } from '../../ui/Avatar'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'

export function RivalCard({
  rival,
  onViewProfile,
  onChallenge,
  hasActiveChallenge,
  names,
}: {
  rival: RivalView
  onViewProfile: () => void
  onChallenge: () => void
  hasActiveChallenge: boolean
  names?: SkuNameSource
}) {
  const latestMessage = rival.messages[rival.messages.length - 1]
  const ledger = rival.ledger
  return (
    <article className="card-surface flex flex-col overflow-hidden">
      <div className="flex items-start gap-3 border-b border-line/70 p-3.5">
        <Avatar
          initials={rival.initials}
          color={rival.avatar_color}
          size="md"
          label={`${rival.name} avatar`}
        />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <h3 className="truncate font-display text-sm font-semibold text-text">{rival.name}</h3>
            <Badge tone="neutral">{rival.archetype_label}</Badge>
          </div>
          <p className="text-[11px] text-text3">
            {rival.spokesperson} · {rival.tagline}
          </p>
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            <Badge tone={capitalConditionTone(rival.capital_condition)}>
              Capital: {capitalConditionLabel(rival.capital_condition)}
            </Badge>
            <Badge tone={rivalryLabelTone(ledger.rivalry_label)}>
              Rivalry: {ledger.rivalry_label}
            </Badge>
          </div>
        </div>
      </div>
      <div className="flex flex-1 flex-col gap-3 p-3.5">
        <p className="line-clamp-2 text-[11px] leading-relaxed text-text2">{rival.bio}</p>
        <div className="grid grid-cols-3 gap-2 text-[10px]">
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Public prints</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{rival.public_prints}</p>
          </div>
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Tape volume</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{formatUsd(rival.public_volume_cents)}</p>
          </div>
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Rivalry score</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{ledger.rivalry_score}</p>
          </div>
        </div>
        <div>
          <p className="mb-1 text-micro tracking-wide text-text3 uppercase">Shared SKUs</p>
          <div className="flex flex-wrap gap-1">
            {ledger.shared_skus.length === 0 ? (
              <span className="text-[10px] text-text3">No overlapping tape activity yet.</span>
            ) : (
              ledger.shared_skus.slice(0, 4).map((sku) => (
                <Badge key={sku} tone="outline" mono className="text-micro" title={sku}>
                  {resolveSkuName(sku, names)}
                </Badge>
              ))
            )}
            {ledger.shared_skus.length > 4 && (
              <span className="num text-[10px] text-text3">+{ledger.shared_skus.length - 4}</span>
            )}
          </div>
        </div>
        <div className="rounded-lg border border-line bg-bg/35 px-2.5 py-2 text-[11px]">
          <p className="text-micro tracking-wide text-text3 uppercase">Recent move</p>
          <p className="mt-0.5 leading-snug text-text2">
            {latestMessage
              ? latestMessage.subject
              : ledger.first_shared_move
                ? `First shared tape move: ${ledger.first_shared_move}`
                : 'Watching the tape for a shared opportunity.'}
          </p>
        </div>
        <div className="mt-auto flex flex-wrap gap-2 pt-1">
          <Button
            variant="secondary"
            size="sm"
            onClick={onViewProfile}
            leftIcon={<Eye className="size-3.5" />}
          >
            View profile
          </Button>
          <Button
            variant="primary"
            size="sm"
            onClick={onChallenge}
            disabled={hasActiveChallenge}
            title={hasActiveChallenge ? 'Finish or decline the current challenge with this rival first' : undefined}
            leftIcon={<Swords className="size-3.5" />}
          >
            Challenge
          </Button>
        </div>
      </div>
    </article>
  )
}

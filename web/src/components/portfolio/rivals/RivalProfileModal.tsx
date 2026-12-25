import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, MessageSquare, Shield } from 'lucide-react'

import { useRivalProfile } from '../../../hooks/portfolioQueries'
import {
  capitalConditionLabel,
  capitalConditionTone,
  rivalryLabelTone,
} from '../../../lib/league'
import { venueLabel } from '../../../lib/enumLabels'
import {
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { Avatar } from '../../ui/Avatar'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { Modal } from '../../ui/Modal'
import { SkeletonRows } from '../../ui/Skeleton'
import { ErrorState } from '../../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { useSkuLookup } from '../../../hooks/useSkuLookup'
import { itemDisplayName } from '../../../lib/skuDisplay'
import { PrintTags } from '../../market/PrintTags'

export function RivalProfileModal({
  firmId,
  onClose,
}: {
  firmId: string | null
  onClose: () => void
}) {
  const profileQuery = useRivalProfile(firmId)
  const profile = profileQuery.data
  const printSkus = useMemo(
    () => [...new Set((profile?.recent_public_prints ?? []).map((print) => print.sku))],
    [profile],
  )
  const printLookup = useSkuLookup(printSkus)
  return (
    <Modal
      open={Boolean(firmId)}
      onClose={onClose}
      size="lg"
      title={profile ? profile.firm.name : 'Rival profile'}
      description={profile ? `${profile.firm.spokesperson} · ${profile.firm.tagline}` : undefined}
      footer={
        <Button variant="secondary" size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
      {profileQuery.isLoading && !profile ? (
        <SkeletonRows rows={8} label="Loading rival profile…" />
      ) : profileQuery.isError || !profile ? (
        <ErrorState
          error={profileQuery.error ?? new Error('Rival profile unavailable')}
          title="Rival profile unavailable"
          onRetry={() => void profileQuery.refetch()}
          compact
        />
      ) : (
        <div className="space-y-4">
          <div className="flex items-start gap-3">
            <Avatar
              initials={profile.firm.initials}
              color={profile.firm.avatar_color}
              size="lg"
              label={`${profile.firm.name} avatar`}
            />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <h3 className="font-display text-lg font-bold text-text">{profile.firm.name}</h3>
                <Badge tone="neutral">{profile.firm.archetype_label}</Badge>
                <Badge tone={capitalConditionTone(profile.firm.capital_condition)}>
                  Capital: {capitalConditionLabel(profile.firm.capital_condition)}
                </Badge>
                <Badge tone={rivalryLabelTone(profile.firm.ledger.rivalry_label)}>
                  {profile.firm.ledger.rivalry_label}
                </Badge>
              </div>
              <p className="mt-1.5 text-xs leading-relaxed text-text2">{profile.firm.bio}</p>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {profile.firm.home_categories.map((category) => (
                  <Badge key={category} tone="info">
                    {humanizeKey(category)}
                  </Badge>
                ))}
                <Badge tone="outline">Risk {humanizeKey(profile.firm.risk_profile)}</Badge>
              </div>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
            <ProfileStat label="Public prints" value={String(profile.firm.public_prints)} />
            <ProfileStat label="Public volume" value={formatUsd(profile.firm.public_volume_cents)} />
            <ProfileStat
              label="Profile vs rival P/L"
              value={`${formatSignedUsd(profile.firm.ledger.profile_public_pnl_cents)} / ${formatSignedUsd(profile.firm.ledger.rival_public_pnl_cents)}`}
            />
            <ProfileStat
              label="Challenges"
              value={`${profile.firm.ledger.challenges_won}W / ${profile.firm.ledger.challenges_played}`}
            />
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <Shield className="size-3.5" aria-hidden /> Recent public prints
            </p>
            {profile.recent_public_prints.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No public prints from this firm yet.
              </p>
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>Item</TH>
                    <TH>Venue</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                    <TH className="text-right">Value</TH>
                  </TR>
                </THead>
                <TBody>
                  {profile.recent_public_prints.slice(0, 8).map((print) => (
                    <TR key={print.id}>
                      <TD className="num whitespace-nowrap text-[10px] text-text3">
                        {formatWorldTime(print.world_time_ms)}
                      </TD>
                      <TD
                        className="max-w-[180px] truncate text-[11px]"
                        title={`${itemDisplayName({ name: printLookup.get(print.sku)?.name, sku: print.sku })} · ${print.sku}`}
                      >
                        {itemDisplayName({ name: printLookup.get(print.sku)?.name, sku: print.sku })}
                      </TD>
                      <TD className="text-[11px]">
                        <span className="flex flex-wrap items-center gap-1">
                          {venueLabel(print.venue)}
                          <PrintTags side={print.side} relatedIds={print.related_ids} />
                        </span>
                      </TD>
                      <TD className="num text-right">{print.qty}</TD>
                      <TD className="num text-right">{formatUsd(print.unit_price_cents)}</TD>
                      <TD className="num text-right font-medium">{formatUsd(print.gross_cents)}</TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            )}
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <MessageSquare className="size-3.5" aria-hidden /> Rival inbox messages
            </p>
            {profile.firm.messages.length === 0 ? (
              <p className="text-[11px] text-text3">No messages from this rival yet.</p>
            ) : (
              <ul className="space-y-1.5">
                {profile.firm.messages.slice(-4).reverse().map((message) => (
                  <li
                    key={message.id}
                    className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                  >
                    <p className="font-medium text-text">{message.subject}</p>
                    <p className="mt-0.5 text-text2">{message.body}</p>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <Link
            to="/news?tab=tape"
            onClick={onClose}
            className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
          >
            Open Global Tape <ArrowRight className="size-3" aria-hidden />
          </Link>
        </div>
      )}
    </Modal>
  )
}

function ProfileStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}

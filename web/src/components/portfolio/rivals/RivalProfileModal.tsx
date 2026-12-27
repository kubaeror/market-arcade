import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, MessageSquare, Shield, Swords } from 'lucide-react'

import { useRivalProfile } from '../../../hooks/portfolioQueries'
import {
  capitalConditionLabel,
  capitalConditionTone,
} from '../../../lib/league'
import {
  agentStatusLabel,
  isActiveAgentStatus,
  publicFirmLedger,
  rivalNoPrintsCopy,
} from '../../../lib/agents'
import { venueLabel } from '../../../lib/enumLabels'
import {
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { AgentStatusBadge } from '../../agents/AgentStatusBadge'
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
  const publicLedger = profile ? publicFirmLedger(profile.firm) : null
  const printSkus = useMemo(
    () => [
      ...new Set([
        ...(profile?.recent_public_prints ?? []).map((print) => print.sku),
        ...(profile?.firm.ledger?.shared_skus ?? []),
      ]),
    ],
    [profile],
  )
  const printLookup = useSkuLookup(printSkus)
  const status = profile?.firm.status
  const active = isActiveAgentStatus(status)
  return (
    <Modal
      open={Boolean(firmId)}
      onClose={onClose}
      size="lg"
      title={profile ? profile.firm.name : 'Rival profile'}
      description={profile ? `${profile.firm.spokesperson} · ${profile.firm.tagline}` : undefined}
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          {firmId && profile && !profileQuery.isError ? (
            <Link
              to={`/directory/${encodeURIComponent(firmId)}`}
              onClick={onClose}
              className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
            >
              Open agent directory profile <ArrowRight className="size-3" aria-hidden />
            </Link>
          ) : (
            <span />
          )}
          <Button variant="secondary" size="sm" onClick={onClose}>
            Close
          </Button>
        </div>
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
          {!active && (
            <div
              role="status"
              className="rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px] leading-relaxed text-text2"
            >
              <span className="font-semibold text-text">
                {agentStatusLabel(status)} firm — public record preserved.
              </span>{' '}
              This firm can no longer be challenged; its public stats and prints remain visible.
            </div>
          )}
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
                <AgentStatusBadge status={status} />
                <Badge tone={capitalConditionTone(profile.firm.capital_condition)}>
                  Capital: {capitalConditionLabel(profile.firm.capital_condition)}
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
                {profile.firm.strategy_style && (
                  <Badge tone="info">Style {humanizeKey(profile.firm.strategy_style)}</Badge>
                )}
                {profile.firm.faction_name && (
                  <Badge tone="neutral">Faction {profile.firm.faction_name}</Badge>
                )}
              </div>
            </div>
          </div>

          {publicLedger && (
            <>
              <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
                <ProfileStat label="Public prints" value={String(profile.firm.public_prints)} />
                <ProfileStat
                  label="Public volume"
                  value={formatUsd(publicLedger.publicVolumeCents)}
                />
                <ProfileStat
                  label="Net worth"
                  value={
                    profile.firm.net_worth_cents != null
                      ? formatUsd(profile.firm.net_worth_cents)
                      : '—'
                  }
                />
                <ProfileStat
                  label="Realized P/L"
                  value={
                    profile.firm.realized_pnl_cents != null
                      ? formatSignedUsd(profile.firm.realized_pnl_cents)
                      : '—'
                  }
                />
                <ProfileStat
                  label="Fees paid"
                  value={
                    profile.firm.fees_cents != null ? formatUsd(profile.firm.fees_cents) : '—'
                  }
                />
                <ProfileStat
                  label="Weekly budget"
                  value={
                    profile.firm.weekly_budget_cents != null
                      ? formatUsd(profile.firm.weekly_budget_cents)
                      : '—'
                  }
                />
                <ProfileStat
                  label="Public P/L"
                  value={formatSignedUsd(publicLedger.publicPnlCents)}
                />
                <ProfileStat
                  label="Auctions won"
                  value={String(publicLedger.auctionWins)}
                />
                <ProfileStat
                  label="Reputation"
                  value={String(profile.firm.reputation ?? 0)}
                />
                <ProfileStat
                  label="Trust"
                  value={
                    profile.firm.trust_bps != null
                      ? `${(profile.firm.trust_bps / 100).toFixed(1)}%`
                      : '—'
                  }
                />
                <ProfileStat
                  label="Career tier"
                  value={`Tier ${profile.firm.career_tier ?? 1}`}
                />
                <ProfileStat
                  label="Ownership"
                  value={
                    profile.firm.parent_firm_id
                      ? `Spin-off of ${profile.firm.parent_firm_id}`
                      : 'Independent'
                  }
                />
              </div>
              {(profile.firm.aliases ?? []).length > 0 && (
                <div className="flex flex-wrap gap-1 text-[10px]">
                  {(profile.firm.aliases ?? []).map((alias) => (
                    <Badge key={alias} tone="outline">
                      Formerly {alias}
                    </Badge>
                  ))}
                </div>
              )}
              <div className="rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px]">
                <p className="text-micro tracking-wide text-text3 uppercase">
                  Public ledger summary
                </p>
                <p className="num mt-0.5 text-text2">
                  {`${publicLedger.challengesWon}W / ${publicLedger.challengesPlayed} challenges · ${publicLedger.wantedPosts} wanted posts`}
                </p>
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {publicLedger.sharedSkus.length === 0 ? (
                    <span className="text-[10px] text-text3">
                      No public traded SKUs recorded.
                    </span>
                  ) : (
                    publicLedger.sharedSkus.slice(0, 6).map((sku) => (
                      <Badge
                        key={sku}
                        tone="outline"
                        mono
                        className="text-micro"
                        title={sku}
                      >
                        {itemDisplayName({ name: printLookup.get(sku)?.name, sku })}
                      </Badge>
                    ))
                  )}
                </div>
              </div>
            </>
          )}

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <Shield className="size-3.5" aria-hidden /> Recent public prints
            </p>
            {profile.recent_public_prints.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                {rivalNoPrintsCopy(status)}
              </p>
            ) : (
              <Table>
                <caption className="sr-only">
                  Recent public prints for {profile.firm.name}
                </caption>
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
                        {itemDisplayName({
                          name: printLookup.get(print.sku)?.name,
                          sku: print.sku,
                        })}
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

          {(profile.npc_rivalries ?? []).length > 0 && (
            <div>
              <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
                <Swords className="size-3.5" aria-hidden /> Firm rivalries
              </p>
              <ul className="space-y-1.5">
                {(profile.npc_rivalries ?? []).slice(0, 4).map((rivalry) => (
                  <li
                    key={rivalry.key}
                    className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                  >
                    <p className="font-medium text-text">
                      {rivalry.firm_a_name} vs {rivalry.firm_b_name}
                    </p>
                    <p className="mt-0.5 text-text2">
                      {rivalry.a_fills} fills · {rivalry.b_fills} fills ·{' '}
                      {formatUsd(rivalry.a_volume_cents)} / {formatUsd(rivalry.b_volume_cents)} ·{' '}
                      {humanizeKey(rivalry.status)}
                    </p>
                    <p className="mt-0.5 text-[10px] text-text3">
                      Intensity {(rivalry.intensity_bps / 100).toFixed(0)}% · price war{' '}
                      {rivalry.price_war_bps} bps
                      {rivalry.top_sku_name ? ` · top SKU ${rivalry.top_sku_name}` : ''}
                    </p>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {(profile.npc_challenges ?? []).length > 0 && (
            <div>
              <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
                <Swords className="size-3.5" aria-hidden /> NPC challenges
              </p>
              <ul className="space-y-1.5">
                {(profile.npc_challenges ?? []).slice(0, 4).map((challenge) => (
                  <li
                    key={challenge.id}
                    className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                  >
                    <p className="font-medium text-text">
                      {challenge.challenger_name} vs {challenge.challenged_name}
                    </p>
                    <p className="mt-0.5 text-text2">
                      {humanizeKey(challenge.kind)} · {humanizeKey(challenge.status)}
                      {challenge.resolution ? ` · ${humanizeKey(challenge.resolution)}` : ''}
                    </p>
                  </li>
                ))}
              </ul>
            </div>
          )}

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <MessageSquare className="size-3.5" aria-hidden /> Rival inbox messages
            </p>
            {profile.firm.messages.length === 0 ? (
              <p className="text-[11px] text-text3">
                {active
                  ? 'No messages from this rival yet.'
                  : 'No rival messages from this archived firm.'}
              </p>
            ) : (
              <ul className="space-y-1.5">
                {profile.firm.messages
                  .slice(-4)
                  .reverse()
                  .map((message) => (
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

import { Link } from 'react-router-dom'
import { ArrowRight, Building2, MessageSquare, Shield } from 'lucide-react'

import { useAgentProfile } from '../../hooks/directoryQueries'
import { useRivalProfile } from '../../hooks/portfolioQueries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import {
  agentNoActivityCopy,
  agentStatusLabel,
  capitalTierLabel,
  isActiveAgentStatus,
  publicFirmLedger,
  workflowRoleLabel,
} from '../../lib/agents'
import { venueLabel } from '../../lib/enumLabels'
import {
  formatDuration,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { resolveSkuName } from '../../lib/itemNames'
import { AgentProfileRealism } from './AgentProfileRealism'
import { AgentStatusBadge } from './AgentStatusBadge'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function AgentProfileModal({
  agentId,
  onClose,
}: {
  agentId: string | null
  onClose: () => void
}) {
  const profileQuery = useAgentProfile(agentId)
  const rivalQuery = useRivalProfile(agentId)
  const profile = profileQuery.data
  const rival = rivalQuery.data?.firm
  const publicLedger = rival ? publicFirmLedger(rival) : null
  const skus = [
    ...(profile?.public_stats.skus ?? []),
    ...(publicLedger?.sharedSkus ?? []),
  ]
  const skuNames = useCatalogNames(skus)
  const emptyActivityCopy = profile ? agentNoActivityCopy(profile.status) : ''

  return (
    <Modal
      open={Boolean(agentId)}
      onClose={onClose}
      size="lg"
      title="Agent profile"
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          <Link
            to="/news?tab=tape"
            onClick={onClose}
            className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
          >
            Open Global Tape <ArrowRight className="size-3" aria-hidden />
          </Link>
          <Button variant="secondary" size="sm" onClick={onClose}>
            Close
          </Button>
        </div>
      }
    >
      {profileQuery.isLoading && !profile ? (
        <SkeletonRows rows={8} label="Loading agent profile…" />
      ) : profileQuery.isError || !profile ? (
        <ErrorState
          error={profileQuery.error ?? new Error('Agent profile unavailable')}
          title="Agent profile unavailable"
          onRetry={() => void profileQuery.refetch()}
          compact
        />
      ) : (
        <div className="space-y-4">
          {!isActiveAgentStatus(profile.status) && (
            <div
              role="status"
              className="rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px] leading-relaxed text-text2"
            >
              <span className="font-semibold text-text">
                {agentStatusLabel(profile.status)} firm — public record preserved.
              </span>{' '}
              {profile.became_former_at_ms != null
                ? `Became inactive ${formatWorldTime(profile.became_former_at_ms)}.`
                : 'No longer active.'}
            </div>
          )}

          <div className="flex items-start gap-3">
            <Avatar
              initials={profile.initials}
              color={profile.avatar_color}
              size="lg"
              label={`${profile.name} avatar`}
            />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <h3 className="font-display text-lg font-bold text-text">{profile.name}</h3>
                <AgentStatusBadge status={profile.status} />
                <Badge tone="neutral">{profile.archetype_label}</Badge>
                {profile.is_analyst && <Badge tone="info">Analyst</Badge>}
                {profile.is_former && <Badge tone="warn">Archived</Badge>}
              </div>
              <p className="mt-1 text-xs font-medium text-text2">{profile.tagline}</p>
              <p className="mt-1.5 text-xs leading-relaxed text-text2">{profile.bio}</p>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {profile.home_categories.map((category) => (
                  <Badge key={category} tone="info">
                    {humanizeKey(category)}
                  </Badge>
                ))}
                <Badge tone="outline">Risk {humanizeKey(profile.risk_profile)}</Badge>
                <Badge tone="lavender">{capitalTierLabel(profile.capital_tier)}</Badge>
                {profile.strategy_style && (
                  <Badge tone="info">Style {humanizeKey(profile.strategy_style)}</Badge>
                )}
                {profile.faction_name && (
                  <Badge tone="neutral">Faction {profile.faction_name}</Badge>
                )}
              </div>
            </div>
          </div>

          {profile.strategy_traits.length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">Strategy traits</p>
              <div className="flex flex-wrap gap-1.5">
                {profile.strategy_traits.map((trait) => (
                  <Badge key={trait} tone="outline">
                    {humanizeKey(trait)}
                  </Badge>
                ))}
              </div>
            </div>
          )}

          <div>
            <p className="micro-label mb-1.5 text-text3">Firm metadata &amp; reputation</p>
            <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
              <ProfileStat
                label="Strategy style"
                value={profile.strategy_style ? humanizeKey(profile.strategy_style) : '—'}
              />
              <ProfileStat
                label="Risk tolerance"
                value={
                  profile.risk_tolerance_bps != null
                    ? `${Math.round(profile.risk_tolerance_bps / 100)}%`
                    : '—'
                }
              />
              <ProfileStat
                label="Planning horizon"
                value={profile.horizon_ticks != null ? `${profile.horizon_ticks} ticks` : '—'}
              />
              <ProfileStat
                label="Career tier"
                value={`Tier ${profile.career_tier ?? 1} · ${profile.promotions ?? 0} up / ${
                  profile.demotions ?? 0
                } down`}
              />
              <ProfileStat label="Reputation" value={String(profile.reputation ?? 0)} />
              <ProfileStat
                label="Trust"
                value={
                  profile.trust_bps != null
                    ? `${(profile.trust_bps / 100).toFixed(1)}%`
                    : '—'
                }
              />
              <ProfileStat
                label="Ownership"
                value={
                  profile.parent_firm_id
                    ? `Spin-off of ${profile.parent_firm_id}`
                    : 'Independent'
                }
              />
              <ProfileStat
                label="Aliases"
                value={
                  (profile.aliases ?? []).length > 0 ? `${(profile.aliases ?? []).length} recorded` : '—'
                }
              />
            </div>
            {(profile.aliases ?? []).length > 0 && (
              <div className="mt-2 flex flex-wrap gap-1">
                {(profile.aliases ?? []).map((alias) => (
                  <Badge key={alias} tone="outline">
                    Formerly {alias}
                  </Badge>
                ))}
              </div>
            )}
            {(profile.rebrand_history ?? []).length > 0 && (
              <ul className="mt-2 space-y-1 text-[10px] text-text3">
                {(profile.rebrand_history ?? []).slice(-3).map((record) => (
                  <li key={`${record.at_ms}-${record.new_slug}`}>
                    {record.old_name} → {record.new_name}
                    {record.at_ms > 0 ? ` · ${formatWorldTime(record.at_ms)}` : ''}
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
            <ProfileStat
              label="Joined"
              value={profile.joined_at_ms > 0 ? formatWorldTime(profile.joined_at_ms) : '—'}
            />
            <ProfileStat
              label="Tenure"
              value={profile.joined_at_ms > 0 ? formatDuration(profile.tenure_ms) : '—'}
            />
            <ProfileStat
              label="Became inactive"
              value={
                profile.became_former_at_ms != null
                  ? formatWorldTime(profile.became_former_at_ms)
                  : '—'
              }
            />
            <ProfileStat
              label="Last public print"
              value={
                profile.public_stats.last_print_ms != null
                  ? formatWorldTime(profile.public_stats.last_print_ms)
                  : '—'
              }
            />
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <Building2 className="size-3.5" aria-hidden /> Public activity
            </p>
            <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
              <ProfileStat label="Public prints" value={String(profile.public_stats.prints)} />
              <ProfileStat
                label="Public volume"
                value={formatUsd(profile.public_stats.volume_cents)}
              />
              <ProfileStat
                label="Buy volume"
                value={formatUsd(profile.public_stats.buy_cents)}
              />
              <ProfileStat
                label="Sell volume"
                value={formatUsd(profile.public_stats.sell_cents)}
              />
            </div>
            {profile.public_stats.skus.length > 0 ? (
              <div className="mt-2">
                <p className="mb-1 text-micro tracking-wide text-text3 uppercase">Traded SKUs</p>
                <div className="flex flex-wrap gap-1">
                  {profile.public_stats.skus.map((sku) => (
                    <Badge key={sku} tone="outline" mono className="text-micro" title={sku}>
                      {resolveSkuName(sku, skuNames)}
                    </Badge>
                  ))}
                </div>
              </div>
            ) : (
              <p className="mt-2 text-[11px] text-text3">{emptyActivityCopy}</p>
            )}
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <Shield className="size-3.5" aria-hidden /> Recent public prints
            </p>
            {profile.recent_prints.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                {emptyActivityCopy}
              </p>
            ) : (
              <Table>
                <caption className="sr-only">Recent public prints for {profile.name}</caption>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>Item</TH>
                    <TH>Venue</TH>
                    <TH>Role</TH>
                    <TH>Counterparty</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                    <TH className="text-right">Value</TH>
                  </TR>
                </THead>
                <TBody>
                  {profile.recent_prints.slice(0, 8).map((print) => (
                    <TR key={print.tape_id}>
                      <TD className="num whitespace-nowrap text-[10px] text-text3">
                        {formatWorldTime(print.world_time_ms)}
                      </TD>
                      <TD
                        className="max-w-[180px] truncate text-[11px]"
                        title={`${print.item_name} · ${print.sku}`}
                      >
                        {print.item_name || resolveSkuName(print.sku, skuNames)}
                      </TD>
                      <TD className="text-[11px]">{venueLabel(print.venue)}</TD>
                      <TD className="text-[11px]">{workflowRoleLabel(print.role)}</TD>
                      <TD className="max-w-[140px] truncate text-[11px]">
                        {print.counterparty_name}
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

          <AgentProfileRealism
            sponsorships={profile.sponsorships}
            trackRecord={profile.analyst_track_record}
          />

          {(profile.npc_rivalries ?? []).length > 0 && (
            <div>
              <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
                <MessageSquare className="size-3.5" aria-hidden /> NPC rivalries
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
                      {rivalry.a_fills} / {rivalry.b_fills} fills ·{' '}
                      {(rivalry.intensity_bps / 100).toFixed(0)}% intensity ·{' '}
                      {humanizeKey(rivalry.status)}
                    </p>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {(profile.npc_challenges ?? []).length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">NPC challenges</p>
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

          {rival && publicLedger && (
            <div>
              <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
                <MessageSquare className="size-3.5" aria-hidden /> Public performance &amp; ledger
              </p>
              <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
                <ProfileStat
                  label="Net worth"
                  value={
                    rival.net_worth_cents != null
                      ? formatUsd(rival.net_worth_cents)
                      : '—'
                  }
                />
                <ProfileStat
                  label="Realized P/L"
                  value={
                    rival.realized_pnl_cents != null
                      ? formatSignedUsd(rival.realized_pnl_cents)
                      : '—'
                  }
                />
                <ProfileStat
                  label="Fees paid"
                  value={rival.fees_cents != null ? formatUsd(rival.fees_cents) : '—'}
                />
                <ProfileStat label="Auctions won" value={String(publicLedger.auctionWins)} />
              </div>
              <div className="mt-2 grid gap-2 text-[11px] sm:grid-cols-2">
                <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
                  <p className="text-micro tracking-wide text-text3 uppercase">Public ledger</p>
                  <p className="num mt-0.5 text-[11px] text-text2">
                    {`${formatSignedUsd(publicLedger.publicPnlCents)} public P/L · ${formatUsd(
                      publicLedger.publicVolumeCents,
                    )} public volume`}
                  </p>
                  <p className="mt-1 text-[10px] text-text3">
                    {publicLedger.challengesPlayed > 0
                      ? `${publicLedger.challengesPlayed} challenge${
                          publicLedger.challengesPlayed === 1 ? '' : 's'
                        } played · ${publicLedger.challengesWon} won by firm · ${
                          publicLedger.wantedPosts
                        } wanted posts`
                      : `${
                          isActiveAgentStatus(profile.status)
                            ? 'No recorded challenges yet'
                            : 'No recorded challenges'
                        } · ${publicLedger.wantedPosts} wanted posts`}
                  </p>
                </div>
                <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
                  <p className="text-micro tracking-wide text-text3 uppercase">
                    Public traded SKUs
                  </p>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {publicLedger.sharedSkus.length === 0 ? (
                      <span className="text-[10px] text-text3">
                        No public traded SKUs recorded.
                      </span>
                    ) : (
                      publicLedger.sharedSkus.slice(0, 4).map((sku) => (
                        <Badge key={sku} tone="outline" mono className="text-micro" title={sku}>
                          {resolveSkuName(sku, skuNames)}
                        </Badge>
                      ))
                    )}
                  </div>
                </div>
              </div>
            </div>
          )}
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

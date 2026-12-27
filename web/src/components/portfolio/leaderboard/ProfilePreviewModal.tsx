import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, ExternalLink } from 'lucide-react'

import type { LeaderboardItem } from '../../../api/types'
import { useRivalProfile } from '../../../hooks/portfolioQueries'
import { cn } from '../../../lib/cn'
import {
  agentStatusLabel,
  isActiveAgentStatus,
  rivalNoPrintsCopy,
} from '../../../lib/agents'
import { difficultyLabel, venueLabel } from '../../../lib/enumLabels'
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
import { buttonClasses } from '../../ui/buttonClasses'
import { Modal } from '../../ui/Modal'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { useSkuLookup } from '../../../hooks/useSkuLookup'
import { itemDisplayName } from '../../../lib/skuDisplay'
import { PrintTags } from '../../market/PrintTags'

export function ProfilePreviewModal({
  selected,
  onClose,
  divisionName,
}: {
  selected: LeaderboardItem | null
  onClose: () => void
  divisionName: string | null
}) {
  const isBot = selected?.participant_type === 'bot'
  const rivalQuery = useRivalProfile(isBot && selected ? selected.participant_id : null)
  const rival = rivalQuery.data
  const printSkus = useMemo(
    () => [...new Set((rival?.recent_public_prints ?? []).map((print) => print.sku))],
    [rival],
  )
  const printLookup = useSkuLookup(printSkus)
  const botStatus = rival?.firm.status ?? selected?.status
  return (
    <Modal
      open={Boolean(selected)}
      onClose={onClose}
      size="lg"
      title="Profile preview"
      footer={
        selected ? (
          <div className="flex w-full flex-wrap items-center justify-between gap-2">
            {selected.participant_type === 'profile' ? (
              <Link
                to={`/office/public/${encodeURIComponent(selected.participant_id)}`}
                onClick={onClose}
                className={buttonClasses('primary', 'sm')}
              >
                <ExternalLink className="size-3.5" aria-hidden /> Visit office
              </Link>
            ) : (
              <div className="flex flex-wrap items-center gap-2">
                <Link
                  to={`/directory/${encodeURIComponent(selected.participant_id)}`}
                  onClick={onClose}
                  className={buttonClasses('primary', 'sm')}
                >
                  <ExternalLink className="size-3.5" aria-hidden /> Open agent profile
                </Link>
                <Link
                  to="/portfolio?tab=rivals"
                  onClick={onClose}
                  className={buttonClasses('secondary', 'sm')}
                >
                  <ArrowRight className="size-3.5" aria-hidden /> Open Rivals
                </Link>
              </div>
            )}
            <Button variant="ghost" size="sm" onClick={onClose}>
              Close
            </Button>
          </div>
        ) : undefined
      }
    >
      {selected && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center gap-3">
            <Avatar
              initials={selected.initials}
              color={selected.avatar_color}
              size="lg"
              label={`${selected.name} avatar`}
            />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <h3 className="font-display text-lg font-bold text-text">{selected.name}</h3>
                {selected.participant_type === 'profile' ? (
                  <Badge tone="info">{difficultyLabel(selected.difficulty)}</Badge>
                ) : (
                  <>
                    <Badge tone="warn">{humanizeKey(selected.archetype ?? 'bot firm')}</Badge>
                    <AgentStatusBadge status={botStatus} />
                  </>
                )}
              </div>
              {rival?.firm && (
                <p className="mt-1 text-[11px] text-text2">
                  {rival.firm.tagline} · Spokesperson {rival.firm.spokesperson}
                </p>
              )}
            </div>
          </div>

          {isBot && !isActiveAgentStatus(botStatus) && (
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px] text-text2">
              <span className="font-semibold text-text">
                {agentStatusLabel(botStatus)} firm — public record preserved.
              </span>{' '}
              This firm is no longer active; its public profile and prints remain available.
            </div>
          )}

          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <MiniStat label="Rank" value={`#${selected.rank}`} />
            <MiniStat label="Net worth" value={formatUsd(selected.net_worth_cents)} />
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">7D change</p>
              {selected.change_7d_cents != null ? (
                <p
                  className={cn(
                    'num mt-0.5 text-xs font-semibold',
                    selected.change_7d_cents >= 0 ? 'text-profit' : 'text-loss',
                  )}
                >
                  {formatSignedUsd(selected.change_7d_cents)}
                </p>
              ) : (
                <p className="num mt-0.5 text-xs text-text3">—</p>
              )}
            </div>
            <MiniStat label="Division" value={divisionName ?? 'Unranked'} />
          </div>

          <div>
            <p className="micro-label mb-1.5 text-text3">Titles</p>
            <div className="flex flex-wrap gap-1.5">
              {selected.titles.length === 0 ? (
                <span className="text-[11px] text-text3">No titles yet.</span>
              ) : (
                selected.titles.map((title) => (
                  <Badge key={title} tone="lavender">
                    {humanizeKey(title)}
                  </Badge>
                ))
              )}
            </div>
          </div>

          {rival?.firm && (
            <div className="space-y-3 rounded-card border border-line bg-bg/40 p-3 text-[11px]">
              <div>
                <p className="font-display text-xs font-semibold text-text">
                  About {rival.firm.name}
                </p>
                <p className="mt-1 leading-relaxed text-text2">{rival.firm.bio}</p>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  <Badge tone="neutral">Path {humanizeKey(rival.firm.path)}</Badge>
                  <Badge tone="info">Risk {humanizeKey(rival.firm.risk_profile)}</Badge>
                  <Badge tone="lavender">Capital tier {rival.firm.capital_tier}</Badge>
                </div>
              </div>
              <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                <MiniStat label="Public prints" value={String(rival.firm.public_prints)} />
                <MiniStat
                  label="Public volume"
                  value={formatUsd(rival.firm.public_volume_cents)}
                />
                <MiniStat
                  label="Net worth"
                  value={
                    rival.firm.net_worth_cents != null
                      ? formatUsd(rival.firm.net_worth_cents)
                      : '—'
                  }
                />
                <MiniStat
                  label="Realized P/L"
                  value={
                    rival.firm.realized_pnl_cents != null
                      ? formatSignedUsd(rival.firm.realized_pnl_cents)
                      : '—'
                  }
                />
              </div>
            </div>
          )}

          {rival && rival.recent_public_prints.length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">Recent public prints</p>
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>Item</TH>
                    <TH>Venue</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                  </TR>
                </THead>
                <TBody>
                  {rival.recent_public_prints.slice(0, 6).map((print) => (
                    <TR key={print.id}>
                      <TD className="num text-[10px] text-text3">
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
                    </TR>
                  ))}
                </TBody>
              </Table>
            </div>
          )}
          {isBot && rival && rival.recent_public_prints.length === 0 && (
            <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
              {rivalNoPrintsCopy(botStatus)}
            </p>
          )}
          {isBot && !rival && !rivalQuery.isLoading && (
            <p className="text-[11px] text-text3">
              Detailed firm newsroom coverage appears when this firm becomes one of your rivals.
            </p>
          )}
        </div>
      )}
    </Modal>
  )
}

function MiniStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}

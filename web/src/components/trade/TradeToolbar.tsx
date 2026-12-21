import type { PartnerInfo } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { TRADE_SORTS, type TradeFilters } from '../../lib/tradeFilters'
import { Select } from '../ui/Select'
import { InlineError } from '../ui/States'

export interface TradeToolbarProps {
  partners: PartnerInfo[]
  partnerId: string
  selectedPartner: PartnerInfo | null
  total: number
  filters: TradeFilters
  partnersError: unknown
  onRetryPartners: () => void
  onPartnerChange: (id: string) => void
  onFilterChange: (patch: Partial<TradeFilters>) => void
  onCopyLink?: () => void
}

export function TradeToolbar({
  partners,
  partnerId,
  selectedPartner,
  total,
  filters,
  partnersError,
  onRetryPartners,
  onPartnerChange,
  onFilterChange,
  onCopyLink,
}: TradeToolbarProps) {
  const partnerOption = (partner: PartnerInfo) => ({
    value: partner.id,
    label: partner.unlocked ? partner.name : `${partner.name} (locked)`,
    disabled: !partner.unlocked,
  })
  const partnerGroups =
    partners.length > 0
      ? [
          {
            label: 'House desk',
            options: partners.filter((partner) => partner.kind === 'trade_desk').map(partnerOption),
          },
          {
            label: 'Bot firms',
            options: partners.filter((partner) => partner.kind === 'bot').map(partnerOption),
          },
          {
            label: 'Contacts',
            options: partners.filter((partner) => partner.kind === 'contact').map(partnerOption),
          },
          {
            label: 'Local profiles',
            options: partners
              .filter((partner) => partner.kind !== 'trade_desk' && partner.kind !== 'bot' && partner.kind !== 'contact')
              .map(partnerOption),
          },
        ].filter((group) => group.options.length > 0)
      : undefined
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-panel border border-line bg-surface px-3 py-2">
      <label className="flex min-w-0 items-center gap-2 text-[11px] text-text3">
        <span className="whitespace-nowrap">Trade with:</span>
        <Select
          aria-label="Trade partner"
          size="sm"
          value={partnerId}
          onChange={onPartnerChange}
          containerClassName="min-w-[170px] max-w-[260px]"
          options={
            partners.length > 0
              ? []
              : [{ value: 'trade_desk', label: 'VAULT730 Trade Desk' }]
          }
          groups={partnerGroups}
        />
      </label>
      {selectedPartner && (
        <span className="num hidden text-[11px] text-text3 sm:inline">
          {selectedPartner.inventory_positions} positions ·{' '}
          {formatUsd(selectedPartner.vault_balance_cents)} partner Vault
        </span>
      )}
      {partnersError != null && <InlineError error={partnersError} onRetry={onRetryPartners} />}
      <div className="ml-auto flex flex-wrap items-center gap-2">
        <span className="text-[11px] text-text3">
          <span className="num font-semibold text-text2">{total.toLocaleString('en-US')}</span>{' '}
          items
        </span>
        <Select
          aria-label="Sort trade items"
          size="sm"
          value={filters.sort}
          onChange={(value) => onFilterChange({ sort: value as TradeFilters['sort'], page: 1 })}
          containerClassName="w-[190px] sm:w-[230px]"
          options={TRADE_SORTS.map((option) => ({ value: option.value, label: option.label }))}
        />
        {onCopyLink && (
          <button
            type="button"
            onClick={onCopyLink}
            className="h-8 rounded-control border border-line bg-bg/50 px-2.5 text-[11px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-text"
          >
            Copy link
          </button>
        )}
        <button
          type="button"
          aria-pressed={filters.onlyBelowSteam}
          onClick={() => onFilterChange({ onlyBelowSteam: !filters.onlyBelowSteam, page: 1 })}
          className={cn(
            'h-8 rounded-control border px-2.5 text-[11px] font-medium transition-colors',
            filters.onlyBelowSteam
              ? 'border-mint/45 bg-mint/12 text-mint'
              : 'border-line bg-bg/50 text-text2 hover:border-line-strong hover:text-text',
          )}
        >
          Only below Steam
        </button>
      </div>
    </div>
  )
}

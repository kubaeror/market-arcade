import { ArrowLeftRight, Lock } from 'lucide-react'

import type { Contact, PartnerInfo } from '../../api/types'
import { cn } from '../../lib/cn'
import { partnerKindLabel, partnerModelMeta } from '../../lib/exchange'
import { formatUsd } from '../../lib/format'
import { Avatar } from '../ui/Avatar'
import { Badge, Pill } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { InlineError } from '../ui/States'

export interface PartnerSelectorPanelProps {
  partners: PartnerInfo[]
  selectedId: string
  contactsById: Map<string, Contact>
  loading: boolean
  error: unknown
  onRetry: () => void
  onSelect: (partner: PartnerInfo) => void
}

export function PartnerSelectorPanel({
  partners,
  selectedId,
  contactsById,
  loading,
  error,
  onRetry,
  onSelect,
}: PartnerSelectorPanelProps) {
  return (
      <Panel
        title="Choose a partner"
        subtitle="Every partner has its own inventory, valuation model and finite Vault Balance."
        icon={<ArrowLeftRight className="size-4" />}
        tone="lavender-dim"
      >
        {loading ? (
          <p className="text-xs text-text3">Loading partners…</p>
        ) : error ? (
          <InlineError error={error} onRetry={onRetry} />
        ) : (
          <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
            {partners.map((partner) => (
              <PartnerSelectorCard
                key={partner.id}
                partner={partner}
                selected={partner.id === selectedId}
                contact={partner.contact ? contactsById.get(partner.contact) : undefined}
                onSelect={() => {
                  if (partner.unlocked) {
                    onSelect(partner)
                  }
                }}
              />
            ))}
          </div>
        )}
      </Panel>
  )
}

export function PartnerAvatar({ partner, size = 'sm' }: { partner: PartnerInfo; size?: 'xs' | 'sm' | 'md' }) {
  if (partner.kind === 'contact' && partner.contact) {
    return (
      <Avatar
        initials={partner.name
          .split(/\s+/)
          .map((part) => part[0] ?? '')
          .join('')
          .slice(0, 2)}
        color="#2e5d8f"
        accent="#7fb2e5"
        size={size}
      />
    )
  }
  const palette =
    partner.model === 'trade_desk'
      ? { color: '#8a6a1f', accent: '#806cf5' }
      : partner.model === 'sniper'
        ? { color: '#5a2a2a', accent: '#f05f75' }
        : partner.model === 'collector'
          ? { color: '#4b2e7a', accent: '#c084fc' }
          : partner.model === 'whale'
            ? { color: '#1f5570', accent: '#b7a7ff' }
            : { color: '#374151', accent: '#9ca3af' }
  const initials = partner.kind === 'trade_desk'
    ? 'TD'
    : partner.name
        .split(/\s+/)
        .map((part) => part[0] ?? '')
        .join('')
        .slice(0, 2)
  return <Avatar initials={initials || 'P'} color={palette.color} accent={palette.accent} size={size} />
}

function PartnerSelectorCard({
  partner,
  selected,
  contact,
  onSelect,
}: {
  partner: PartnerInfo
  selected: boolean
  contact?: import('../../api/types').Contact
  onSelect: () => void
}) {
  const unlocked = partner.unlocked
  return (
    <button
      type="button"
      onClick={onSelect}
      disabled={!unlocked}
      aria-pressed={selected}
      className={cn(
        'flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition-all',
        selected
          ? 'border-lavender/50 bg-lavender/8 shadow-[0_0_0_1px_rgba(128,108,245,0.18)]'
          : 'border-line bg-bg/40 hover:border-line-strong hover:bg-white/[0.02]',
        !unlocked && 'cursor-not-allowed opacity-55',
      )}
    >
      {contact ? (
        <Avatar initials={contact.avatar.initials} color={contact.avatar.color} accent={contact.avatar.accent} size="sm" />
      ) : (
        <PartnerAvatar partner={partner} size="sm" />
      )}
      <div className="min-w-0 flex-1">
        <div className="flex items-center justify-between gap-2">
          <p className="truncate font-display text-xs font-semibold text-text">{partner.name}</p>
          {selected && <Pill active className="px-1.5 py-0 text-[9px]">Selected</Pill>}
        </div>
        <p className="mt-0.5 truncate text-[10px] text-text3">
          {partnerKindLabel(partner.kind)} · {partnerModelMeta(partner.model).label}
        </p>
        <div className="mt-1.5 flex flex-wrap items-center gap-1">
          {!unlocked ? (
            <Badge tone="warn" className="gap-1 px-1.5 py-0 text-[9px]">
              <Lock className="size-2.5" aria-hidden /> Locked — meet in Network
            </Badge>
          ) : contact ? (
            <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
              Trust L{contact.level}
            </Badge>
          ) : (
            <Badge tone="lavender-dim" className="px-1.5 py-0 text-[9px]">
              {partner.inventory_positions} positions
            </Badge>
          )}
          {unlocked && (
            <span className="num text-[10px] text-text3">{formatUsd(partner.vault_balance_cents)} Vault</span>
          )}
        </div>
      </div>
    </button>
  )
}

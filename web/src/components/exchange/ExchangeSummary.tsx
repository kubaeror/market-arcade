import { ArrowLeftRight, CheckCircle2, Clock3, Sparkles, TriangleAlert } from 'lucide-react'

import type { Contact, ExchangePreview, PartnerInfo } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  exchangePreviewDecisionMeta,
  partnerKindLabel,
  partnerModelMeta,
} from '../../lib/exchange'
import { formatRateBps, formatUsd } from '../../lib/format'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { InlineError } from '../ui/States'
import { PartnerAvatar } from './PartnerSelector'

export interface ExchangeSummaryPanelProps {
  selectedPartner: PartnerInfo | null
  selectedContact?: Contact
  counterId: string | null
  hasTerms: boolean
  topupError: string | null
  preview: ExchangePreview | null
  previewError: unknown
  previewLoading: boolean
  onRetryPreview: () => void
  onSetProfileTopup: (value: string) => void
  message: string
  onMessageChange: (value: string) => void
  submitError: unknown
  canSubmit: boolean
  isPending: boolean
  onSubmit: () => void
}

export function ExchangeSummaryPanel({
  selectedPartner,
  selectedContact,
  counterId,
  hasTerms,
  topupError,
  preview,
  previewError,
  previewLoading,
  onRetryPreview,
  onSetProfileTopup,
  message,
  onMessageChange,
  submitError,
  canSubmit,
  isPending,
  onSubmit,
}: ExchangeSummaryPanelProps) {
  const decisionMeta = preview ? exchangePreviewDecisionMeta(preview.decision) : null
  const proposerDecision =
    preview && counterId === null && preview.partner.kind === 'profile'
      ? exchangePreviewDecisionMeta('manual')
      : decisionMeta

  return (
    <Panel
      title="Deal summary"
      subtitle={selectedPartner ? `${partnerKindLabel(selectedPartner.kind)} · ${partnerModelMeta(selectedPartner.model).label}` : 'Select a partner'}
      icon={<Sparkles className="size-4" />}
      tone="lavender"
      className="xl:sticky xl:top-24"
    >
      {selectedPartner ? (
        <div className="space-y-4">
          <div className="flex items-start gap-3 rounded-xl border border-line bg-bg/50 p-3">
            {selectedContact ? (
              <Avatar initials={selectedContact.avatar.initials} color={selectedContact.avatar.color} accent={selectedContact.avatar.accent} size="sm" />
            ) : (
              <PartnerAvatar partner={selectedPartner} />
            )}
            <div className="min-w-0">
              <p className="font-display text-sm font-semibold text-text">{selectedPartner.name}</p>
              <p className="mt-0.5 text-[11px] leading-relaxed text-text2">
                {partnerModelMeta(selectedPartner.model).blurb}
              </p>
              <div className="mt-1.5 flex flex-wrap gap-1.5">
                <Badge tone="lavender-dim">{partnerKindLabel(selectedPartner.kind)}</Badge>
                <Badge tone="outline">Margin {formatRateBps(selectedPartner.margin_bps, 1)}</Badge>
                <Badge tone="outline">Counter band {formatRateBps(selectedPartner.counter_max_shortfall_bps, 1)}</Badge>
              </div>
            </div>
          </div>

          {counterId && (
            <div className="flex items-start gap-2 rounded-control border border-lavender/30 bg-lavender/8 px-3 py-2 text-[11px] text-lavender">
              <ArrowLeftRight className="mt-0.5 size-3.5 shrink-0" aria-hidden />
              <span>Countering an existing offer. Sending replaces the old offer with these terms.</span>
            </div>
          )}

          {!hasTerms ? (
            <div className="rounded-xl border border-dashed border-line-strong px-4 py-6 text-center">
              <p className="text-xs leading-relaxed text-text3">
                Add items or a Vault top-up on either side. The partner valuation, commission, balance
                after and acceptance result will appear here before you send.
              </p>
            </div>
          ) : topupError ? (
            <p className="text-xs text-loss">{topupError}</p>
          ) : previewError ? (
            <InlineError error={previewError} onRetry={() => onRetryPreview()} />
          ) : previewLoading && !preview ? (
            <p className="text-xs text-text3">Quoting partner valuation…</p>
          ) : preview ? (
            <>
              <dl className="space-y-1.5 text-xs">
                <SummaryRow label="Patron value of your items" value={formatUsd(preview.profile_gives_value_cents)} />
                <SummaryRow label="Partner value of received items" value={formatUsd(preview.partner_gives_value_cents)} />
                <SummaryRow
                  label={`Exchange commission (${formatRateBps(preview.commission_bps, 1)})`}
                  value={formatUsd(preview.commission_cents)}
                />
                {preview.profile_topup_cents > 0 && (
                  <SummaryRow label="Your Vault top-up" value={formatUsd(preview.profile_topup_cents)} />
                )}
                {preview.partner_topup_cents > 0 && (
                  <SummaryRow
                    label="Partner Vault top-up to you"
                    value={`−${formatUsd(preview.partner_topup_cents)}`}
                  />
                )}
                <div className="my-2 border-t border-line" />
                <SummaryRow
                  strong
                  label="Vault Balance required"
                  value={formatUsd(preview.profile_required_vault_cents)}
                />
                <SummaryRow
                  label="Vault Balance after"
                  value={formatUsd(preview.profile_vault_balance_cents - preview.profile_required_vault_cents)}
                  tone={
                    preview.profile_vault_balance_cents - preview.profile_required_vault_cents < 0
                      ? 'loss'
                      : 'default'
                  }
                />
                <SummaryRow
                  label="Partner Vault after"
                  value={formatUsd(preview.partner_vault_balance_cents - preview.partner_required_vault_cents)}
                  tone={
                    preview.partner_vault_balance_cents - preview.partner_required_vault_cents < 0
                      ? 'loss'
                      : 'default'
                  }
                />
              </dl>

              {preview.reason && (
                <p className="rounded-control border border-line bg-bg/60 px-3 py-2 text-[11px] leading-relaxed text-text2">
                  {preview.reason}
                </p>
              )}

              {proposerDecision && (
                <div
                  className={cn(
                    'space-y-1 rounded-control border px-3 py-2',
                    proposerDecision.tone === 'profit' && 'border-profit/35 bg-profit/8',
                    proposerDecision.tone === 'lavender' && 'border-lavender/35 bg-lavender/8',
                    proposerDecision.tone === 'loss' && 'border-loss/35 bg-loss/8',
                    proposerDecision.tone === 'info' && 'border-info/35 bg-info/8',
                  )}
                >
                  <p className="flex items-center gap-1.5 font-display text-xs font-semibold">
                    {proposerDecision.tone === 'profit' ? (
                      <CheckCircle2 className="size-3.5" aria-hidden />
                    ) : proposerDecision.tone === 'loss' ? (
                      <TriangleAlert className="size-3.5" aria-hidden />
                    ) : (
                      <Clock3 className="size-3.5" aria-hidden />
                    )}
                    {proposerDecision.label}
                  </p>
                  <p className="text-[11px] leading-relaxed text-text2">{proposerDecision.note}</p>
                  {preview.counter_profile_topup_cents != null && preview.counter_profile_topup_cents > 0 && (
                    <Button
                      size="xs"
                      variant="secondary"
                      className="mt-1"
                      onClick={() => onSetProfileTopup((preview.counter_profile_topup_cents! / 100).toFixed(2))}
                    >
                      Set top-up to {formatUsd(preview.counter_profile_topup_cents)}
                    </Button>
                  )}
                </div>
              )}

              {(!preview.items_valid || !preview.profile_can_afford || !preview.partner_can_afford) && (
                <ul className="space-y-1 text-[11px] text-loss">
                  {!preview.items_valid && <li>Some selected items are locked, escrowed or no longer available.</li>}
                  {!preview.profile_can_afford && <li>Your Vault Balance cannot cover the top-up and commission.</li>}
                  {!preview.partner_can_afford && <li>The partner cannot cover its Vault top-up.</li>}
                </ul>
              )}
            </>
          ) : null}

          <label className="block space-y-1">
            <span className="micro-label text-text3">Message (optional)</span>
            <textarea
              value={message}
              onChange={(event) => onMessageChange(event.target.value.slice(0, 240))}
              rows={2}
              placeholder="Add a short note for the partner…"
              className="w-full resize-none rounded-control border border-line bg-bg/70 px-3 py-2 text-xs text-text outline-none focus:border-lavender-dim/50"
            />
          </label>

          {submitError != null && <InlineError error={submitError} />}

          <Button
            fullWidth
            variant="primary"
            loading={isPending}
            disabled={!canSubmit}
            leftIcon={<ArrowLeftRight className="size-4" />}
            onClick={onSubmit}
          >
            {counterId ? 'Send counter offer' : 'Request trade'}
          </Button>
          <p className="text-center text-[10px] leading-relaxed text-text3">
            Offers expire after 12 game hours. Accepted trades settle atomically; received items get a
            30-minute purchase lock.
          </p>
        </div>
      ) : (
        <p className="text-xs text-text3">Pick a partner above to start building a trade.</p>
      )}
    </Panel>
  )
}

export function SummaryRow({
  label,
  value,
  strong = false,
  tone = 'default',
}: {
  label: string
  value: string
  strong?: boolean
  tone?: 'default' | 'loss'
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className={cn('text-[11px]', strong ? 'font-semibold text-text' : 'text-text3')}>{label}</dt>
      <dd
        className={cn(
          'num text-right',
          strong ? 'text-sm font-semibold' : 'text-xs',
          tone === 'loss' ? 'text-loss' : strong ? 'text-text' : 'text-text2',
        )}
      >
        {value}
      </dd>
    </div>
  )
}

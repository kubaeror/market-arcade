import { useMemo } from 'react'
import { ArrowRight, RefreshCw, Sparkles } from 'lucide-react'

import type { TradeUpResultResponse } from '../../api/types'
import { editionLabel, rarityColor, rarityLabel, wearLabel } from '../../lib/catalogFacets'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatFloatMicro, formatUsd, formatWorldTime } from '../../lib/format'
import { shortRef } from '../../lib/actorLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatTechnicalIdTag } from '../../lib/exportSanitize'
import { formatNormalizedFloatPercent } from '../../lib/vault'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'
import { Modal } from '../ui/Modal'
import { RarityBar } from '../ui/RarityBar'

/** Result reveal modal shown after a server-signed Trade-Up contract. */
export function TradeUpRevealModal(props: {
  open: boolean
  result: TradeUpResultResponse | null
  onClose: () => void
}) {
  if (!props.result) {
    return null
  }
  return <TradeUpRevealContent {...props} result={props.result} />
}

function TradeUpRevealContent({
  open,
  result,
  onClose,
}: {
  open: boolean
  result: TradeUpResultResponse
  onClose: () => void
}) {
  const outputSku = result.output_sku
  const lookupSkus = useMemo(() => [outputSku], [outputSku])
  const lookup = useSkuLookup(lookupSkus)
  const color = rarityColor(result.output_rarity)
  const catalogItem = lookup.get(result.output_sku)
  const name = itemDisplayName({
    name: catalogItem?.name,
    base_name: catalogItem?.base_name,
    sku: result.output_sku,
    base_id: result.output_base_id,
  })
  const wearText = wearLabel(result.wear)
  const variant = [
    wearText && !name.toLowerCase().includes(wearText.toLowerCase()) ? wearText : null,
    editionLabel(result.edition),
    result.pattern_label ?? null,
  ]
    .filter(Boolean)
    .join(' · ')
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Sparkles className="size-4 text-lavender" aria-hidden /> Trade-Up complete
        </span>
      }
      description="The contract rolled on the server — inputs were consumed and the forged instance is locked on Market in your inventory (available on Vault/Trade immediately)."
      size="md"
      footer={
        <>
          <Button variant="secondary" onClick={onClose} leftIcon={<RefreshCw className="size-4" />}>
            Sign another contract
          </Button>
          <ButtonLink to="/inventory" onClick={onClose} variant="primary" size="md" rightIcon={<ArrowRight className="size-4" aria-hidden />}>
            View in inventory
          </ButtonLink>
        </>
      }
    >
      <div className="space-y-4" data-testid="tradeup-result">
        <div
          className="relative overflow-hidden rounded-panel border border-line-strong p-4 animate-slide-up"
          style={{
            background: `radial-gradient(90% 120% at 50% 0%, ${color}33 0%, var(--color-canvas) 74%)`,
          }}
        >
          <div className="bg-grid pointer-events-none absolute inset-0 opacity-25" aria-hidden />
          <div className="relative flex flex-col items-center text-center">
            <Badge tone="lavender">
              <Sparkles className="size-3" aria-hidden /> Forged · {editionLabel(result.edition) ?? result.edition}
            </Badge>
            <div className="relative mt-3 flex size-36 items-center justify-center rounded-panel border border-line-strong bg-black/30 shadow-pop">
              <img src="/vault-mark.svg" alt="" className="size-16 opacity-80" />
              <span className="num absolute bottom-2 left-1/2 -translate-x-1/2 rounded border border-line bg-black/65 px-1.5 py-0.5 text-micro text-text2">
                {formatFloatMicro(result.float_micro)}
              </span>
            </div>
            <h3 className="mt-3 font-display text-xl font-bold tracking-tight text-text" title={name}>
              {name}
            </h3>
            <div className="mt-1.5 flex flex-wrap items-center justify-center gap-1.5">
              <RarityPill label={rarityLabel(result.output_rarity)} color={color} />
              {variant && <span className="text-xs text-text2">{variant}</span>}
            </div>
            <div className="mt-3 flex flex-wrap items-center justify-center gap-x-4 gap-y-1 text-xs">
              <span className="num">
                <span className="text-micro tracking-wide text-text3 uppercase">Est. value </span>
                <span className="font-semibold text-profit">
                  {formatUsd(result.estimated_value_cents)}
                </span>
              </span>
              <span className="num">
                <span className="text-micro tracking-wide text-text3 uppercase">Cost basis </span>
                <span className="text-text2">{formatUsd(result.cost_basis_cents)}</span>
              </span>
            </div>
            <RarityBar color={color} className="mt-3" />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-xs">
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Contract</p>
            <p className="num mt-0.5 text-text">
              {result.consumed_instance_ids.length} inputs → 1 output
            </p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Normalized float avg</p>
            <p className="num mt-0.5 text-text">
              {formatNormalizedFloatPercent(result.normalized_float_avg_micro)}
            </p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Pattern seed</p>
            <p className="num mt-0.5 text-text2">
              {result.pattern_seed}
              {result.pattern_label ? ` · ${result.pattern_label}` : ''}
            </p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Locked on Market until</p>
            <p className="num mt-0.5 text-warn">{formatWorldTime(result.lock_until_ms)}</p>
          </div>
          <div className="col-span-2">
            <p className="text-micro tracking-wide text-text3 uppercase">Output instance</p>
            <p className="num mt-0.5 truncate text-text2" title={formatTechnicalIdTag(result.output_instance_id)}>
              instance {shortRef(result.output_instance_id)}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-center gap-2">
          <ButtonLink
            to={`/market/${encodeURIComponent(result.output_sku)}`}
            onClick={onClose}
            variant="secondary"
            size="sm"
          >
            Open on Market
          </ButtonLink>
          <ButtonLink
            to={`/inventory?search=${encodeURIComponent(result.output_sku)}`}
            onClick={onClose}
            variant="ghost"
            size="sm"
          >
            Find in inventory
          </ButtonLink>
        </div>
        <p className="text-center text-micro text-text3">
          The forged item is in your inventory. Market lock applies; available on Vault/Trade
          immediately.
        </p>
      </div>
    </Modal>
  )
}

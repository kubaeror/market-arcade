import type { Dispatch, SetStateAction } from 'react'

import { isApiError } from '../../api/client'
import type {
  GameAutoSellResult,
  GameOutcomeRef,
  GamePreferencesPatch,
  GameResultSellLine,
  GameResultSellPreviewResponse,
  GameResultSellRequest,
  GameResultSellResultResponse,
  GameResultSkippedGroup,
  GameResultSoldGroup,
} from '../../api/games'
import type {
  BuybackLineRequest,
  BuybackPreviewResponse,
  BuybackResultResponse,
  InventoryItem,
} from '../../api/types'
import type { KeyedPreviewResult } from '../../hooks/useKeyedPreview'
import type { PendingGameRequest } from '../../lib/gameRequests'
import type { GameOutcomeGroup } from '../../lib/gameOutcomeGroups'
import { itemDisplayName } from '../../lib/skuDisplay'

export const MAX_THRESHOLD_CENTS = 1_000_000_000

export type DialogState =
  | { kind: 'single' }
  | { kind: 'batch'; mode: 'all' | 'below'; scopeSku?: string }
  | { kind: 'auto' }

export function outcomeName(
  outcome: GameOutcomeRef,
  nameForSku?: (sku: string) => string | undefined,
): string {
  return itemDisplayName({
    display_name: outcome.display_name,
    name: nameForSku?.(outcome.sku),
    sku: outcome.sku,
  })
}

export function canonicalOutcomeKey(outcome: Pick<GameOutcomeRef, 'kind' | 'item_id'>): string {
  return `${outcome.kind}:${outcome.item_id}`
}

export interface PreviewLineGroup {
  sku: string
  name: string
  itemIds: string[]
  qty: number
  selectedQty: number
  skippedQty: number
  quoteCents: number
  intrinsicMinCents: number | null
  intrinsicMaxCents: number | null
  skipReasons: string[]
  errors: string[]
}

export interface GameResultActionsProps {
  outcomes: GameOutcomeRef[]
  thresholdDefault?: number | null
  onDone?: () => void
  /** World time used to treat expired cached locks as inert. */
  worldTimeMs?: number
  /** Optional screen-level catalog name resolver for SKU fallbacks. */
  nameForSku?: (sku: string) => string | undefined
  /** Server-authoritative auto-sell summary; sold refs are removed from actions. */
  autoSell?: GameAutoSellResult | null
}

export interface GameResultActionsModel {
  kept: boolean
  setKept: Dispatch<SetStateAction<boolean>>
  dialog: DialogState | null
  thresholdInput: string
  setThresholdInput: Dispatch<SetStateAction<string>>
  singleSubmitting: boolean
  singleExecuteError: unknown
  singleResult: BuybackResultResponse | null
  batchPending: PendingGameRequest<GameResultSellRequest> | null
  setBatchPending: Dispatch<SetStateAction<PendingGameRequest<GameResultSellRequest> | null>>
  batchSubmitting: boolean
  batchExecuteError: unknown
  setBatchExecuteError: Dispatch<SetStateAction<unknown>>
  batchResult: GameResultSellResultResponse | null
  autoPending: PendingGameRequest<GamePreferencesPatch> | null
  setAutoPending: Dispatch<SetStateAction<PendingGameRequest<GamePreferencesPatch> | null>>
  autoSubmitting: boolean
  autoExecuteError: unknown
  setAutoExecuteError: Dispatch<SetStateAction<unknown>>
  autoSaved: boolean
  marketListOpen: boolean
  setMarketListOpen: Dispatch<SetStateAction<boolean>>
  activeOutcomes: GameOutcomeRef[]
  autoSoldCount: number
  singleOutcome: GameOutcomeRef | null
  groups: GameOutcomeGroup<GameOutcomeRef>[]
  marketListEntries: InventoryItem[]
  outcomeLabel: (outcome: GameOutcomeRef) => string
  lineName: (line: {
    kind: string
    item_id: string
    sku: string
    display_name?: string | null
  }) => string
  sellDisabled: boolean
  marketDisabled: boolean
  blocked: Array<{ outcome: GameOutcomeRef; reasons: string[] }>
  singleRequest: BuybackLineRequest[]
  singleRequestKey: string
  singlePreview: KeyedPreviewResult<BuybackPreviewResponse>
  thresholdCents: number | null | undefined
  scopedOutcomes: GameOutcomeRef[]
  batchBody: GameResultSellRequest | null
  batchBodyKey: string
  batchPreview: KeyedPreviewResult<GameResultSellPreviewResponse>
  thresholdInvalid: boolean
  singleTotal: number | undefined
  batchError: unknown
  batchPreviewData: GameResultSellPreviewResponse | null
  batchSoldUnits: number
  batchCanConfirm: boolean
  batchNeedsRetry: boolean
  singleRetry: boolean
  autoRetry: boolean
  previewGroups: PreviewLineGroup[]
  fallbackName: (sku: string, displayName?: string | null) => string
  soldGroups: GameResultSoldGroup[]
  skippedGroups: GameResultSkippedGroup[]
  failedItemLabel: string | null
  batchDialogTitle: string
  thresholdId: string
  autoThresholdId: string
  singleOpen: boolean
  batchOpen: boolean
  autoOpen: boolean
  batchBelowMode: boolean
  openSingle: () => void
  openBatch: (mode: 'all' | 'below', scopeSku?: string) => void
  openAuto: () => void
  closeDialog: () => void
  finish: () => void
  executeSingle: () => Promise<void>
  executeBatch: () => Promise<void>
  executeAutoSave: () => Promise<void>
  listOnMarket: () => void
  changeBatchThreshold: (value: string) => void
  changeAutoThreshold: (value: string) => void
}

export function buildPreviewLineGroups(
  lines: GameResultSellLine[],
  lineName: (line: {
    kind: string
    item_id: string
    sku: string
    display_name?: string | null
  }) => string,
): PreviewLineGroup[] {
  const previewGroups: PreviewLineGroup[] = []
  const bySku = new Map<string, PreviewLineGroup>()
  for (const line of lines) {
    const key = line.sku || line.item_id
    let group = bySku.get(key)
    if (!group) {
      group = {
        sku: key,
        name: lineName({
          kind: line.kind,
          item_id: line.item_id,
          sku: line.sku,
          display_name: line.display_name,
        }),
        itemIds: [],
        qty: 0,
        selectedQty: 0,
        skippedQty: 0,
        quoteCents: 0,
        intrinsicMinCents: null,
        intrinsicMaxCents: null,
        skipReasons: [],
        errors: [],
      }
      bySku.set(key, group)
      previewGroups.push(group)
    }
    group.itemIds.push(line.item_id)
    group.qty += line.qty
    if (line.current_intrinsic_value_cents != null) {
      group.intrinsicMinCents =
        group.intrinsicMinCents == null
          ? line.current_intrinsic_value_cents
          : Math.min(group.intrinsicMinCents, line.current_intrinsic_value_cents)
      group.intrinsicMaxCents =
        group.intrinsicMaxCents == null
          ? line.current_intrinsic_value_cents
          : Math.max(group.intrinsicMaxCents, line.current_intrinsic_value_cents)
    }
    if (line.selected) {
      group.selectedQty += line.qty
      group.quoteCents += line.buyback_total_cents ?? 0
    } else {
      group.skippedQty += line.qty
    }
    if (line.skip_reason && !group.skipReasons.includes(line.skip_reason)) {
      group.skipReasons.push(line.skip_reason)
    }
    if (line.error) {
      group.errors.push(
        `${lineName({
          kind: line.kind,
          item_id: line.item_id,
          sku: line.sku,
          display_name: line.display_name,
        })} · ${line.error.code} — ${line.error.message}`,
      )
    }
  }
  return previewGroups
}

export function buildSoldGroups(
  batchResult: GameResultSellResultResponse,
  fallbackName: (sku: string, displayName?: string | null) => string,
): GameResultSoldGroup[] {
  if (batchResult.sold_groups && batchResult.sold_groups.length > 0) {
    return batchResult.sold_groups
  }
  const bySku = new Map<string, GameResultSoldGroup>()
  for (const line of batchResult.sold) {
    const existing = bySku.get(line.sku)
    if (existing) {
      existing.qty += line.qty
      existing.proceeds_cents += line.proceeds_cents
    } else {
      bySku.set(line.sku, {
        sku: line.sku,
        display_name: fallbackName(line.sku),
        qty: line.qty,
        proceeds_cents: line.proceeds_cents,
      })
    }
  }
  return [...bySku.values()]
}

export function buildSkippedGroups(
  batchResult: GameResultSellResultResponse,
  fallbackName: (sku: string, displayName?: string | null) => string,
): GameResultSkippedGroup[] {
  if (batchResult.skipped_groups && batchResult.skipped_groups.length > 0) {
    return batchResult.skipped_groups
  }
  const byKey = new Map<string, GameResultSkippedGroup>()
  for (const line of batchResult.skipped) {
    const reason = line.skip_reason ?? 'skipped'
    const key = `${line.sku}:${reason}`
    const existing = byKey.get(key)
    if (existing) {
      existing.qty += line.qty
    } else {
      byKey.set(key, {
        sku: line.sku,
        display_name:
          line.display_name ?? fallbackName(line.sku),
        qty: line.qty,
        reason,
      })
    }
  }
  return [...byKey.values()]
}

export function failedBatchItemLabel(
  batchExecuteError: unknown,
  activeOutcomes: GameOutcomeRef[],
  outcomeLabel: (outcome: GameOutcomeRef) => string,
): string | null {
  if (!isApiError(batchExecuteError)) {
    return null
  }
  const itemId = batchExecuteError.extra<string>('item_id')
  const failedOutcome = itemId
    ? activeOutcomes.find((outcome) => outcome.item_id === itemId)
    : undefined
  return failedOutcome ? outcomeLabel(failedOutcome) : itemId ? 'Item' : null
}

export function batchDialogTitleFor(
  dialog: DialogState | null,
  groups: GameOutcomeGroup<GameOutcomeRef>[],
): string {
  const scopedGroup =
    dialog?.kind === 'batch' && dialog.scopeSku
      ? groups.find((group) => group.sku === dialog.scopeSku)
      : null
  return dialog?.kind === 'batch' && dialog.mode === 'below'
    ? 'Sell all below $X'
    : scopedGroup
      ? `Sell all ${scopedGroup.displayName} ×${scopedGroup.qty}`
      : 'Sell all'
}

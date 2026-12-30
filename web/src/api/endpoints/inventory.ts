/** Inventory, lockers, auto-file rules, containers, trade-ups and item systems. */

import { api, type QueryParams } from '../client'
import type {
  ApplyRulesResponse,
  AutoFileRuleInput,
  AutoFileRuleUpdate,
  CertificationPreviewResponse,
  CertificationResultResponse,
  ContainerOpenRequest,
  ContainerOpenResultResponse,
  ContainerPreviewResponse,
  InventoryResponse,
  LockerDeleteResponse,
  LockerMutationResponse,
  MoveInventoryRequest,
  MoveInventoryResponse,
  PedigreeViewResponse,
  RulesResponse,
  StickerCraftPreviewResponse,
  StickerCraftRequest,
  StickerCraftResultResponse,
  StickerScrapeRequest,
  StickerScrapeResultResponse,
  TradeUpPreviewResponse,
  TradeUpRequest,
  TradeUpResultResponse,
} from '../types'

export interface InventoryParams extends QueryParams {
  group_by?: string
  sort?: string
  sort_dir?: string
  category?: string
  rarity?: string
  collection?: string
  locker_id?: string
  status?: string
  source?: string
  kind?: string
  search?: string
  min_value_cents?: number
  max_value_cents?: number
  has_stickers?: boolean
  wear?: string
  edition?: string
  float_min_micro?: number
  float_max_micro?: number
}

export const inventoryApi = {
  list: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory', params),
  groups: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory/groups', params),
  createLocker: (body: { name: string; icon: string; color: string }) =>
    api.post<LockerMutationResponse>('/inventory/lockers', body),
  updateLocker: (id: string, body: { name?: string; icon?: string; color?: string }) =>
    api.patch<LockerMutationResponse>(`/inventory/lockers/${encodeURIComponent(id)}`, body),
  deleteLocker: (id: string) =>
    api.del<LockerDeleteResponse>(`/inventory/lockers/${encodeURIComponent(id)}`),
  move: (body: MoveInventoryRequest) =>
    api.post<MoveInventoryResponse>('/inventory/move', body),
  rules: () => api.get<RulesResponse>('/inventory/rules'),
  createRule: (body: AutoFileRuleInput) =>
    api.post<RulesResponse>('/inventory/rules', body),
  updateRule: (id: string, body: AutoFileRuleUpdate) =>
    api.put<RulesResponse>(`/inventory/rules/${encodeURIComponent(id)}`, body),
  deleteRule: (id: string) =>
    api.del<RulesResponse>(`/inventory/rules/${encodeURIComponent(id)}`),
  reorderRules: (ruleIds: string[]) =>
    api.post<RulesResponse>('/inventory/rules/reorder', { rule_ids: ruleIds }),
  applyRules: (dryRun: boolean) =>
    api.post<ApplyRulesResponse>('/inventory/rules/apply', { dry_run: dryRun }),
}

export const containersApi = {
  preview: (body: ContainerOpenRequest) =>
    api.post<ContainerPreviewResponse>('/containers/preview', body),
  open: (body: ContainerOpenRequest) =>
    api.post<ContainerOpenResultResponse>('/containers/open', body),
}

export const tradeupsApi = {
  preview: (body: TradeUpRequest) =>
    api.post<TradeUpPreviewResponse>('/tradeups/preview', body),
  execute: (body: TradeUpRequest) =>
    api.post<TradeUpResultResponse>('/tradeups/execute', body),
}

export const itemSystemsApi = {
  stickerPreview: (instanceId: string, body: StickerCraftRequest) =>
    api.post<StickerCraftPreviewResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/preview`,
      body,
    ),
  stickerApply: (instanceId: string, body: StickerCraftRequest) =>
    api.post<StickerCraftResultResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/apply`,
      body,
    ),
  stickerScrape: (instanceId: string, body: StickerScrapeRequest) =>
    api.post<StickerScrapeResultResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/scrape`,
      body,
    ),
  pedigree: (instanceId: string) =>
    api.get<PedigreeViewResponse>(`/items/${encodeURIComponent(instanceId)}/pedigree`),
  certifyPreview: (instanceId: string) =>
    api.post<CertificationPreviewResponse>('/certify/preview', { instance_id: instanceId }),
  certifyExecute: (instanceId: string) =>
    api.post<CertificationResultResponse>('/certify/execute', { instance_id: instanceId }),
}

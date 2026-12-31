// Office / HQ DTOs.

import type { Avatar } from './core'

export interface OfficeSlots {
  display: number
  wall: number
  desk_floor: number
}

export interface OfficeCatalogItemView {
  id: string
  name: string
  description: string
  slot: string
  color: string
  unlock_kind: string
  unlock_description: string
  unlocked: boolean
}

export interface OfficeThemeView {
  id: string
  name: string
  description: string
  wall: Record<string, unknown>
  floor: Record<string, unknown>
  unlock_kind: string
  unlock_description: string
  unlocked: boolean
}

export interface OfficeCatalogView {
  slots: OfficeSlots
  themes: OfficeThemeView[]
  furniture: OfficeCatalogItemView[]
  decor: OfficeCatalogItemView[]
}

export interface OfficeDisplayItem {
  kind: 'instance' | 'stack' | string
  id: string
  sku: string
}

export interface OfficeDisplayView {
  slot_index: number
  kind: string
  id: string
  sku: string
  name: string
  category: string | null
  stickers: number
}

export interface OfficeGuestNote {
  id: number
  author_id: string
  author_name: string
  author_kind: string
  tone: string
  text: string
  at_ms: number
  template_id: string
}

export interface OfficeLayout {
  theme: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display: Array<OfficeDisplayItem | null>
}

export interface OfficeView {
  profile_id: string
  theme: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display: Array<OfficeDisplayItem | null>
  display_items: OfficeDisplayView[]
  guestbook: OfficeGuestNote[]
  visits: number
  last_refresh_ms: number
  catalog: OfficeCatalogView
}

export interface OfficeResponse {
  revision: number
  world_time_ms: number
  office: OfficeView
}

export interface OfficePublicView {
  profile_id: string
  name: string
  avatar: Avatar
  theme: string
  theme_name: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display_items: OfficeDisplayView[]
  guestbook: OfficeGuestNote[]
  visits: number
}

export interface OfficePublicResponse extends OfficePublicView {
  revision: number
  world_time_ms: number
}

export interface OfficeLayoutSaveResponse {
  revision: number
  world_time_ms: number
  layout: OfficeLayout
  office: OfficeView
}

export interface OfficeGuestbookResponse {
  revision: number
  world_time_ms: number
  new_notes: OfficeGuestNote[]
  office: OfficeView
}

export interface OfficeVisitResponse {
  revision: number
  world_time_ms: number
  visits: number
  office: OfficePublicView
}

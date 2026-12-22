/** Display naming for APIs that return SKU/base ids without names. */

const PREFIXES = [
  ['skin-', 'Skin'],
  ['sticker-', 'Sticker'],
  ['crate-', 'Container'],
  ['key-', 'Key'],
  ['collectible-', 'Collectible'],
  ['agent-', 'Agent'],
  ['patch-', 'Patch'],
  ['music_kit-', 'Music Kit'],
  ['music-kit-', 'Music Kit'],
  ['keychain-', 'Charm'],
  ['pin-', 'Pin'],
  ['graffiti-', 'Graffiti'],
] as const

const WEAR_TOKENS = new Set(['fn', 'mw', 'ft', 'ww', 'bs'])
const EDITION_TOKENS = new Set(['normal', 'stattrak', 'souvenir'])

const WEAR_LABELS: Record<string, string> = {
  fn: 'Factory New',
  mw: 'Minimal Wear',
  ft: 'Field-Tested',
  ww: 'Well-Worn',
  bs: 'Battle-Scarred',
}

const ACRONYMS = new Set([
  'ak',
  'awp',
  'm4a1',
  'm4a4',
  'usp',
  'ssg',
  'mp5',
  'mp7',
  'mp9',
  'p90',
  'p250',
  'mac',
  'galil',
  'famas',
  'tec',
  'cz75',
  'mag',
  'sg',
  'xm1014',
  'm249',
  'negev',
  'nova',
  'scar',
  'g3sg1',
  'bizon',
  'r8',
  'hkp2000',
  'dual',
])

/** Canonical Valve/Steam weapon casing, keyed by normalized token. */
const WEAPON_NAMES: Record<string, string> = {
  ak: 'AK-47',
  ak47: 'AK-47',
  m4a1: 'M4A1-S',
  m4a1s: 'M4A1-S',
  m4a4: 'M4A4',
  awp: 'AWP',
  usp: 'USP-S',
  usps: 'USP-S',
  ssg: 'SSG 08',
  ssg08: 'SSG 08',
  p90: 'P90',
  p250: 'P250',
  mp5: 'MP5-SD',
  mp5sd: 'MP5-SD',
  mp7: 'MP7',
  mp9: 'MP9',
  mac10: 'MAC-10',
  tec9: 'Tec-9',
  cz75: 'CZ75-Auto',
  cz75auto: 'CZ75-Auto',
  galil: 'Galil AR',
  galilar: 'Galil AR',
  famas: 'FAMAS',
  sg553: 'SG 553',
  aug: 'AUG',
  xm1014: 'XM1014',
  m249: 'M249',
  negev: 'Negev',
  nova: 'Nova',
  mag7: 'MAG-7',
  sawedoff: 'Sawed-Off',
  bizon: 'PP-Bizon',
  ppbizon: 'PP-Bizon',
  r8: 'R8 Revolver',
  r8revolver: 'R8 Revolver',
  deagle: 'Desert Eagle',
  deserteagle: 'Desert Eagle',
  p2000: 'P2000',
  hkp2000: 'P2000',
  dualberettas: 'Dual Berettas',
  fiveseven: 'Five-SeveN',
  glock: 'Glock-18',
  glock18: 'Glock-18',
  scout: 'Scout',
  bayonet: 'Bayonet',
  bowieknife: 'Bowie Knife',
  butterflyknife: 'Butterfly Knife',
  falchionknife: 'Falchion Knife',
  flipknife: 'Flip Knife',
  gutknife: 'Gut Knife',
  huntsmanknife: 'Huntsman Knife',
  m9bayonet: 'M9 Bayonet',
  navajaknife: 'Navaja Knife',
  nomadknife: 'Nomad Knife',
  paracordknife: 'Paracord Knife',
  skeletonknife: 'Skeleton Knife',
  stilettoknife: 'Stiletto Knife',
  survivalknife: 'Survival Knife',
  talonknife: 'Talon Knife',
  ursusknife: 'Ursus Knife',
  classicknife: 'Classic Knife',
  shadowdaggers: 'Shadow Daggers',
  karambit: 'Karambit',
  knife: 'Knife',
  gloves: 'Gloves',
  handwraps: 'Hand Wraps',
  sportgloves: 'Sport Gloves',
  specialistgloves: 'Specialist Gloves',
  drivergloves: 'Driver Gloves',
  motogloves: 'Moto Gloves',
  brokenfanggloves: 'Broken Fang Gloves',
  hydragloves: 'Hydra Gloves',
  bloodhoundgloves: 'Bloodhound Gloves',
}

const KNIFE_KEYS = new Set([
  'bayonet',
  'bowieknife',
  'butterflyknife',
  'falchionknife',
  'flipknife',
  'gutknife',
  'huntsmanknife',
  'm9bayonet',
  'navajaknife',
  'nomadknife',
  'paracordknife',
  'skeletonknife',
  'stilettoknife',
  'survivalknife',
  'talonknife',
  'ursusknife',
  'classicknife',
  'shadowdaggers',
  'karambit',
  'knife',
  'gloves',
  'handwraps',
  'sportgloves',
  'specialistgloves',
  'drivergloves',
  'motogloves',
  'brokenfanggloves',
  'hydragloves',
  'bloodhoundgloves',
])

/** Known team/player/event casing that slugification would otherwise flatten. */
const BRAND_NAMES: Record<string, string> = {
  ibuypower: 'iBUYPOWER',
  m0nesy: 'm0NESY',
  zywoo: 'ZywOo',
  themongolz: 'The MongolZ',
  g2esports: 'G2 Esports',
  parivision: 'PARIVISION',
  furia: 'FURIA',
  mouz: 'MOUZ',
  '3dmax': '3DMAX',
  cloud9: 'Cloud9',
  natusvincere: 'Natus Vincere',
  navi: 'Natus Vincere',
  ninjasinpyjamas: 'Ninjas in Pyjamas',
  nip: 'Ninjas in Pyjamas',
  fnatic: 'Fnatic',
  mousesports: 'mousesports',
  faze: 'FaZe Clan',
  fazec: 'FaZe Clan',
  fazclan: 'FaZe Clan',
  astralis: 'Astralis',
  vitality: 'Vitality',
  teamvitality: 'Team Vitality',
  mongolz: 'The MongolZ',
  g2: 'G2 Esports',
  spirit: 'Team Spirit',
  virtus: 'Virtus.pro',
  fazeclan: 'FaZe Clan',
  teamspirit: 'Team Spirit',
  heroic: 'Heroic',
  teamliquid: 'Team Liquid',
  gambit: 'Gambit Esports',
  virtuspro: 'Virtus.pro',
  ence: 'ENCE',
  complexity: 'Complexity',
  evilgeniuses: 'Evil Geniuses',
  mibr: 'MIBR',
  imperial: 'Imperial',
  eternalfire: 'Eternal Fire',
  aurora: 'Aurora',
  nemiga: 'Nemiga',
  betboom: 'BetBoom',
  lynnvision: 'Lynn Vision',
  rareatom: 'Rare Atom',
  tyloo: 'TYLOO',
  flyquest: 'FlyQuest',
  m80: 'M80',
  nrg: 'NRG',
  fluxo: 'Fluxo',
  redcanids: 'RED Canids',
  kru: 'KRÜ',
  leviatan: 'Leviatán',
  katowice: 'Katowice',
  cologne: 'Cologne',
  copenhagen: 'Copenhagen',
  paris: 'Paris',
  austin: 'Austin',
  budapest: 'Budapest',
  shanghai: 'Shanghai',
  rio: 'Rio',
  stockholm: 'Stockholm',
  antwerp: 'Antwerp',
  berlin: 'Berlin',
  london: 'London',
  boston: 'Boston',
  atlanta: 'Atlanta',
  krakow: 'Krakow',
  columbus: 'Columbus',
  clujnapoca: 'Cluj-Napoca',
  dreamhack: 'DreamHack',
  esl: 'ESL',
  blast: 'BLAST',
  iem: 'IEM',
  pgl: 'PGL',
  starladder: 'StarLadder',
  perfectworld: 'Perfect World',
  major: 'Major',
}

const FINISH_LABELS: Record<string, string> = {
  holo: 'Holo',
  holographic: 'Holo',
  foil: 'Foil',
  gold: 'Gold',
  paper: 'Paper',
  glitter: 'Glitter',
  lenticular: 'Lenticular',
}

const RAW_ID_PREFIX =
  /^(inst[_-]|stk[_-]|item[_-]|base[_-]|sku[_-]|skin-|sticker-|crate-|key-|collectible-|agent-|patch-|music[_-]kit-|keychain-|graffiti-|pin-)/i

function normalizeToken(token: string): string {
  return token.toLowerCase().replace(/[^a-z0-9]/g, '')
}

/**
 * True when a value looks like an internal id/SKU rather than a human-facing
 * display name. Such values must never be used as the primary item title.
 */
export function isRawItemId(value: string | null | undefined): boolean {
  if (!value) {
    return true
  }
  const trimmed = value.trim()
  if (!trimmed) {
    return true
  }
  if (RAW_ID_PREFIX.test(trimmed)) {
    return true
  }
  if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(trimmed)) {
    return true
  }
  if (/^\d+$/.test(trimmed)) {
    return true
  }
  if (/^[0-9a-f]{6,}$/i.test(trimmed) && /\d/.test(trimmed)) {
    return true
  }
  return false
}

function formatWord(word: string): string {
  const key = normalizeToken(word)
  if (!key) {
    return word
  }
  const brand = BRAND_NAMES[key]
  if (brand) {
    return brand
  }
  const weapon = WEAPON_NAMES[key]
  if (weapon) {
    return weapon
  }
  if (/^\d+$/.test(word)) {
    return word
  }
  if (key === 'ii' || key === 'iii' || key === 'iv') {
    return key.toUpperCase()
  }
  const lower = word.toLowerCase()
  if (ACRONYMS.has(lower) || /^[a-z]+\d+[a-z0-9-]*$/i.test(word)) {
    return word.toUpperCase()
  }
  return lower.charAt(0).toUpperCase() + lower.slice(1)
}

/** Formats tokens with brand/weapon phrase awareness, longest phrase first. */
function formatTokenList(tokens: string[]): string {
  const words: string[] = []
  let index = 0
  while (index < tokens.length) {
    let matched: { label: string; next: number } | null = null
    for (let length = Math.min(3, tokens.length - index); length >= 1; length--) {
      const key = tokens
        .slice(index, index + length)
        .map(normalizeToken)
        .join('')
      const label = BRAND_NAMES[key] ?? WEAPON_NAMES[key]
      if (label) {
        matched = { label, next: index + length }
        break
      }
    }
    if (matched) {
      words.push(matched.label)
      index = matched.next
    } else {
      words.push(formatWord(tokens[index]))
      index += 1
    }
  }
  return words.join(' ')
}

function splitTokens(body: string): string[] {
  return body.split(/[_-]+/).filter(Boolean)
}

const COMPOUND_SLUGS: Array<[RegExp, string]> = [
  [/ak[-_]?47(?=[-_]|$)/gi, 'ak47'],
  [/m4a1[-_]?s(?=[-_]|$)/gi, 'm4a1s'],
  [/usp[-_]?s(?=[-_]|$)/gi, 'usps'],
  [/ssg[-_]?08(?=[-_]|$)/gi, 'ssg08'],
  [/mp5[-_]?sd(?=[-_]|$)/gi, 'mp5sd'],
  [/mac[-_]?10(?=[-_]|$)/gi, 'mac10'],
  [/tec[-_]?9(?=[-_]|$)/gi, 'tec9'],
  [/cz75[-_]?auto(?=[-_]|$)/gi, 'cz75auto'],
  [/five[-_]?seven(?=[-_]|$)/gi, 'fiveseven'],
  [/glock[-_]?18(?=[-_]|$)/gi, 'glock18'],
  [/r8[-_]?revolver(?=[-_]|$)/gi, 'r8revolver'],
  [/mag[-_]?7(?=[-_]|$)/gi, 'mag7'],
  [/pp[-_]?bizon(?=[-_]|$)/gi, 'ppbizon'],
  [/galil[-_]?ar(?=[-_]|$)/gi, 'galilar'],
  [/sg[-_]?553(?=[-_]|$)/gi, 'sg553'],
  [/desert[-_]?eagle(?=[-_]|$)/gi, 'deserteagle'],
  [/dual[-_]?berettas(?=[-_]|$)/gi, 'dualberettas'],
  [/sawed[-_]?off(?=[-_]|$)/gi, 'sawedoff'],
  [/m9[-_]?bayonet(?=[-_]|$)/gi, 'm9bayonet'],
  [/bowie[-_]?knife(?=[-_]|$)/gi, 'bowieknife'],
  [/butterfly[-_]?knife(?=[-_]|$)/gi, 'butterflyknife'],
  [/falchion[-_]?knife(?=[-_]|$)/gi, 'falchionknife'],
  [/flip[-_]?knife(?=[-_]|$)/gi, 'flipknife'],
  [/gut[-_]?knife(?=[-_]|$)/gi, 'gutknife'],
  [/huntsman[-_]?knife(?=[-_]|$)/gi, 'huntsmanknife'],
  [/navaja[-_]?knife(?=[-_]|$)/gi, 'navajaknife'],
  [/nomad[-_]?knife(?=[-_]|$)/gi, 'nomadknife'],
  [/paracord[-_]?knife(?=[-_]|$)/gi, 'paracordknife'],
  [/skeleton[-_]?knife(?=[-_]|$)/gi, 'skeletonknife'],
  [/stiletto[-_]?knife(?=[-_]|$)/gi, 'stilettoknife'],
  [/survival[-_]?knife(?=[-_]|$)/gi, 'survivalknife'],
  [/talon[-_]?knife(?=[-_]|$)/gi, 'talonknife'],
  [/ursus[-_]?knife(?=[-_]|$)/gi, 'ursusknife'],
  [/classic[-_]?knife(?=[-_]|$)/gi, 'classicknife'],
  [/shadow[-_]?daggers(?=[-_]|$)/gi, 'shadowdaggers'],
]

function normalizeSlugCompounds(body: string): string {
  let result = body
  for (const [pattern, replacement] of COMPOUND_SLUGS) {
    result = result.replace(pattern, replacement)
  }
  return result
}

function stripVariantTokens(tokens: string[]): {
  core: string[]
  wear: string | null
  edition: string | null
} {
  const working = [...tokens]
  let wear: string | null = null
  let edition: string | null = null

  const last = working[working.length - 1]?.toLowerCase()
  if (last && (EDITION_TOKENS.has(last) || last === 'st')) {
    edition = last === 'st' ? 'stattrak' : last
    working.pop()
  }
  const maybeWear = working[working.length - 1]?.toLowerCase()
  if (maybeWear && WEAR_TOKENS.has(maybeWear)) {
    wear = maybeWear
    working.pop()
  } else if (edition == null) {
    const maybeEdition = working[working.length - 1]?.toLowerCase()
    if (maybeEdition && (EDITION_TOKENS.has(maybeEdition) || maybeEdition === 'st')) {
      edition = maybeEdition === 'st' ? 'stattrak' : maybeEdition
      working.pop()
    }
    const wearAgain = working[working.length - 1]?.toLowerCase()
    if (wearAgain && WEAR_TOKENS.has(wearAgain)) {
      wear = wearAgain
      working.pop()
    }
  }
  return { core: working, wear, edition }
}

function editionPrefix(edition: string | null): string {
  if (edition === 'stattrak') {
    return 'StatTrak™ '
  }
  if (edition === 'souvenir') {
    return 'Souvenir '
  }
  return ''
}

function formatSkinSlug(body: string): string {
  const { core, wear, edition } = stripVariantTokens(splitTokens(normalizeSlugCompounds(body)))
  const coreJoined = core.join('')
  if (!coreJoined || /^[0-9a-f]+$/i.test(coreJoined)) {
    const id = coreJoined || body.replace(/^[-_]+/, '')
    const wearLabel = wear ? WEAR_LABELS[wear] : null
    if (!id) {
      return `${editionPrefix(edition)}Skin`.trim()
    }
    return `${editionPrefix(edition)}Skin #${id}${wearLabel ? ` (${wearLabel})` : ''}`
  }

  const firstKey = normalizeToken(core[0])
  const firstWeapon = WEAPON_NAMES[firstKey]
  const star = KNIFE_KEYS.has(firstKey) || core.some((token) => KNIFE_KEYS.has(normalizeToken(token)))
  let namePart: string
  if (firstWeapon) {
    const rest = formatTokenList(core.slice(1))
    namePart = rest ? `${firstWeapon} | ${rest}` : firstWeapon
  } else {
    namePart = formatTokenList(core)
  }

  const prefixes: string[] = []
  if (star) {
    prefixes.push('★')
  }
  const editionPart = edition === 'stattrak' ? 'StatTrak™' : edition === 'souvenir' ? 'Souvenir' : ''
  if (editionPart) {
    prefixes.push(editionPart)
  }
  const prefix = prefixes.length > 0 ? `${prefixes.join(' ')} ` : ''
  const wearLabel = wear ? WEAR_LABELS[wear] : null
  return `${prefix}${namePart}${wearLabel ? ` (${wearLabel})` : ''}`
}

function formatStickerSlug(body: string): string {
  const tokens = splitTokens(body)
  if (tokens.length === 0) {
    return 'Sticker'
  }
  if (
    tokens.length === 1 &&
    (/^\d+$/.test(tokens[0]) || /^[0-9a-f]{6,}$/i.test(tokens[0]))
  ) {
    return `Sticker #${tokens[0]}`
  }

  let finish: string | null = null
  const remaining: string[] = []
  for (const token of tokens) {
    const key = normalizeToken(token)
    const finishLabel = FINISH_LABELS[key]
    if (finishLabel && finish == null) {
      finish = finishLabel
    } else {
      remaining.push(token)
    }
  }

  if (remaining.length === 1 && /^\d+$/.test(remaining[0])) {
    return `Sticker #${remaining[0]}`
  }

  let event: string | null = null
  let subjectTokens = remaining
  if (remaining.length >= 3 && /^\d{4}$/.test(remaining[remaining.length - 1])) {
    event = formatTokenList(remaining.slice(-2))
    subjectTokens = remaining.slice(0, -2)
  }

  const subject = formatTokenList(subjectTokens)
  if (!subject) {
    return finish ? `Sticker (${finish})` : 'Sticker'
  }
  const finishPart = finish ? ` (${finish})` : ''
  const eventPart = event ? ` | ${event}` : ''
  return `Sticker | ${subject}${finishPart}${eventPart}`
}

function formatNumericOrSlug(category: string, body: string): string {
  const tokens = splitTokens(body)
  if (tokens.length === 0) {
    return category
  }
  const { core, edition } = stripVariantTokens(tokens)
  const joined = core.join('')
  if (!joined || /^[0-9a-f]+$/i.test(joined)) {
    return `${editionPrefix(edition)}${category} #${joined || body}`
  }
  return `${editionPrefix(edition)}${category} | ${formatTokenList(core)}`
}

/** Human-readable reference for a unique instance id (`inst_...` → `Instance #...`). */
export function instanceDisplayName(id: string | null | undefined): string {
  if (!id || !id.trim()) {
    return 'Instance'
  }
  const raw = id.trim().replace(/^inst[_-]?/i, '')
  return `Instance #${raw.slice(0, 8) || raw}`
}

/** Human-readable reference for a stack id (`stk_...` → `Stack #...`). */
export function stackDisplayName(id: string | null | undefined): string {
  if (!id || !id.trim()) {
    return 'Stack'
  }
  const raw = id.trim().replace(/^stk[_-]?/i, '')
  return `Stack #${raw.slice(0, 8) || raw}`
}

/**
 * Canonical fallback label for a SKU/base id when no catalog display name is
 * available. Never returns a raw id/SKU as the primary label.
 */
export function skuDisplayName(sku: string | null | undefined): string {
  if (!sku || !sku.trim()) {
    return 'Unknown item'
  }
  const value = sku.trim()
  if (value.startsWith('inst_')) {
    const id = value.slice('inst_'.length)
    return `Instance #${id.slice(0, 8) || id}`
  }
  if (value.startsWith('stk_')) {
    const id = value.slice('stk_'.length)
    return `Stack #${id.slice(0, 8) || id}`
  }

  let category: string | null = null
  let body = value
  for (const [prefix, label] of PREFIXES) {
    if (body.startsWith(prefix)) {
      category = label
      body = body.slice(prefix.length)
      break
    }
  }
  if (body.endsWith('_stack')) {
    body = body.slice(0, -'_stack'.length)
  }

  if (category === 'Skin') {
    return formatSkinSlug(body)
  }
  if (category === 'Sticker') {
    return formatStickerSlug(body)
  }
  if (category) {
    return formatNumericOrSlug(category, body)
  }

  const tokens = splitTokens(body)
  const joined = tokens.join('')
  if (!joined) {
    return 'Unknown item'
  }
  if (/^[0-9a-f]+$/i.test(joined)) {
    return `Item #${joined}`
  }
  return formatTokenList(tokens)
}

export interface ItemNameInput {
  display_name?: string | null
  market_hash_name?: string | null
  target_name?: string | null
  item_name?: string | null
  name?: string | null
  base_name?: string | null
  sku?: string | null
  base_id?: string | null
}

/**
 * Resolves the best human-facing item name: server-provided display names win
 * (when they are not raw ids), otherwise a readable fallback from SKU/base id.
 */
export function itemDisplayName(input: ItemNameInput): string {
  const sku = input.sku?.trim() || null
  const baseId = input.base_id?.trim() || null
  const candidates = [
    input.display_name,
    input.market_hash_name,
    input.target_name,
    input.item_name,
    input.name,
    input.base_name,
  ]
  for (const candidate of candidates) {
    if (!candidate) {
      continue
    }
    const trimmed = candidate.trim()
    if (!trimmed) {
      continue
    }
    if (sku && trimmed.toLowerCase() === sku.toLowerCase()) {
      continue
    }
    if (baseId && trimmed.toLowerCase() === baseId.toLowerCase()) {
      continue
    }
    if (isRawItemId(trimmed)) {
      continue
    }
    return trimmed
  }
  return skuDisplayName(sku ?? baseId)
}

/**
 * Legacy compact fallback label (kept for existing consumers/tests).
 * Turns a catalog SKU like `skin-ak47-redline_ft_normal` or a base id like
 * `crate-4669` into a readable fallback label. Prefer `itemDisplayName` or
 * `skuDisplayName` in new UI code.
 */
export function prettySkuName(sku: string): string {
  if (!sku.trim()) {
    return 'Unknown item'
  }
  let value = sku.trim()
  let category = 'Item'
  for (const [prefix, label] of PREFIXES) {
    if (value.startsWith(prefix)) {
      category = label
      value = value.slice(prefix.length)
      break
    }
  }
  if (value.endsWith('_stack')) {
    value = value.slice(0, -'_stack'.length)
  }
  const parts = value.split('_')
  if (parts.length >= 3) {
    const maybeEdition = parts[parts.length - 1]
    const maybeWear = parts[parts.length - 2]
    if (EDITION_TOKENS.has(maybeEdition) && WEAR_TOKENS.has(maybeWear)) {
      parts.splice(parts.length - 2, 2)
    }
  } else if (parts.length === 2) {
    const last = parts[parts.length - 1]
    if (WEAR_TOKENS.has(last) || EDITION_TOKENS.has(last)) {
      parts.pop()
    }
  }
  const joined = parts.join(' ').replace(/-+/g, ' ').trim()
  if (!joined || /^[0-9a-f]+$/i.test(joined)) {
    return `${category} #${value.replace(/^[-_]+/, '') || sku}`
  }
  const words = joined.split(/\s+/).filter(Boolean)
  return words
    .map((word) => {
      const lower = word.toLowerCase()
      if (ACRONYMS.has(lower) || /^[a-z]+\d+[a-z0-9-]*$/i.test(word)) {
        return word.toUpperCase()
      }
      if (/^\d+$/.test(word)) {
        return word
      }
      return word.charAt(0).toUpperCase() + word.slice(1)
    })
    .join(' ')
}

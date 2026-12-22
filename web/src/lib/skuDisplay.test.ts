import { describe, expect, it } from 'vitest'

import {
  instanceDisplayName,
  isRawItemId,
  itemDisplayName,
  prettySkuName,
  skuDisplayName,
  stackDisplayName,
} from './skuDisplay'

describe('prettySkuName', () => {
  it('never returns a raw numeric crate id as the primary label', () => {
    expect(prettySkuName('crate-4669')).toBe('Container #4669')
    expect(prettySkuName('crate-4090_stack')).toBe('Container #4090')
    expect(prettySkuName('key-1389_stack')).toBe('Key #1389')
    expect(prettySkuName('sticker-10369')).toBe('Sticker #10369')
  })

  it('formats readable skin slugs and acronyms', () => {
    expect(prettySkuName('skin-ak47-redline_ft_normal')).toBe('AK47 Redline')
    expect(prettySkuName('skin-awp-asiimov_ww_stattrak')).toBe('AWP Asiimov')
  })

  it('falls back safely for empty input', () => {
    expect(prettySkuName('')).toBe('Unknown item')
    expect(prettySkuName('unknown-xyz')).toBe('Unknown Xyz')
  })
})

describe('isRawItemId', () => {
  it('detects raw SKU/base/instance ids', () => {
    expect(isRawItemId('skin-41061f8a5cc4_fn_normal')).toBe(true)
    expect(isRawItemId('crate-1234')).toBe(true)
    expect(isRawItemId('inst_ab12cd34ef56')).toBe(true)
    expect(isRawItemId('stk_00112233')).toBe(true)
    expect(isRawItemId('41061f8a5cc4')).toBe(true)
    expect(isRawItemId('')).toBe(true)
  })

  it('accepts human display names with Valve punctuation and casing', () => {
    expect(isRawItemId('★ StatTrak™ AK-47 | Redline (Field-Tested)')).toBe(false)
    expect(isRawItemId('Sticker | iBUYPOWER (Holo) | Katowice 2014')).toBe(false)
    expect(isRawItemId('Container #4669')).toBe(false)
  })
})

describe('skuDisplayName', () => {
  it('formats crates, keys, stickers and stack suffixes', () => {
    expect(skuDisplayName('crate-4669')).toBe('Container #4669')
    expect(skuDisplayName('crate-4090_stack')).toBe('Container #4090')
    expect(skuDisplayName('key-1389_stack')).toBe('Key #1389')
    expect(skuDisplayName('sticker-10369')).toBe('Sticker #10369')
    expect(skuDisplayName('sticker-49_stack')).toBe('Sticker #49')
  })

  it('formats weapon slugs with Valve acronyms, wear and editions', () => {
    expect(skuDisplayName('skin-ak47-redline_ft_normal')).toBe('AK-47 | Redline (Field-Tested)')
    expect(skuDisplayName('skin-m4a1-s-hyper-beast_mw_stattrak')).toBe(
      'StatTrak™ M4A1-S | Hyper Beast (Minimal Wear)',
    )
    expect(skuDisplayName('skin-awp-asiimov_ww_stattrak')).toBe(
      'StatTrak™ AWP | Asiimov (Well-Worn)',
    )
    expect(skuDisplayName('skin-usp-s-kill-confirmed_fn_souvenir')).toBe(
      'Souvenir USP-S | Kill Confirmed (Factory New)',
    )
    expect(skuDisplayName('skin-ssg08-scout_bs_normal')).toBe(
      'SSG 08 | Scout (Battle-Scarred)',
    )
    expect(skuDisplayName('skin-bayonet-lore_fn_stattrak')).toBe(
      '★ StatTrak™ Bayonet | Lore (Factory New)',
    )
  })

  it('never exposes hashed skin or instance ids as raw primary labels', () => {
    const hashed = skuDisplayName('skin-41061f8a5cc4_fn_normal')
    expect(hashed).toBe('Skin #41061f8a5cc4 (Factory New)')
    expect(hashed).not.toContain('skin-')
    expect(skuDisplayName('inst_ab12cd34ef56')).toBe('Instance #ab12cd34')
    expect(skuDisplayName('stk_00112233')).toBe('Stack #00112233')
  })

  it('preserves known brand/player/event casing in sticker slugs', () => {
    expect(skuDisplayName('sticker-ibuypower-holo-katowice-2014')).toBe(
      'Sticker | iBUYPOWER (Holo) | Katowice 2014',
    )
    expect(skuDisplayName('sticker-cloud9-foil-cologne-2014')).toBe(
      'Sticker | Cloud9 (Foil) | Cologne 2014',
    )
    expect(skuDisplayName('sticker-3dmax-holo-katowice-2014')).toBe(
      'Sticker | 3DMAX (Holo) | Katowice 2014',
    )
    expect(skuDisplayName('sticker-m0nesy-gold-paris-2023')).toBe(
      'Sticker | m0NESY (Gold) | Paris 2023',
    )
    expect(skuDisplayName('sticker-zywoo-gold-paris-2023')).toBe(
      'Sticker | ZywOo (Gold) | Paris 2023',
    )
    expect(skuDisplayName('sticker-the-mongolz-paper-shanghai-2024')).toBe(
      'Sticker | The MongolZ (Paper) | Shanghai 2024',
    )
    expect(skuDisplayName('sticker-g2-esports-glitter-shanghai-2024')).toBe(
      'Sticker | G2 Esports (Glitter) | Shanghai 2024',
    )
    expect(skuDisplayName('sticker-parivision-paper-budapest-2025')).toBe(
      'Sticker | PARIVISION (Paper) | Budapest 2025',
    )
    expect(skuDisplayName('sticker-furia-gold-austin-2025')).toBe(
      'Sticker | FURIA (Gold) | Austin 2025',
    )
    expect(skuDisplayName('sticker-mouz-holo-copenhagen-2024')).toBe(
      'Sticker | MOUZ (Holo) | Copenhagen 2024',
    )
  })

  it('formats music kits and unknown fallbacks safely', () => {
    expect(skuDisplayName('music_kit-55_st')).toBe('StatTrak™ Music Kit #55')
    expect(skuDisplayName('')).toBe('Unknown item')
    expect(skuDisplayName('unknown-xyz')).toBe('Unknown Xyz')
  })
})

describe('itemDisplayName', () => {
  it('prefers server display names with exact Valve casing/punctuation', () => {
    expect(
      itemDisplayName({
        display_name: '★ StatTrak™ AK-47 | Redline (Field-Tested)',
        sku: 'skin-ak47-redline_ft_stattrak',
      }),
    ).toBe('★ StatTrak™ AK-47 | Redline (Field-Tested)')
    expect(
      itemDisplayName({
        target_name: 'Sticker | iBUYPOWER (Holo) | Katowice 2014',
        sku: 'sticker-49_stack',
      }),
    ).toBe('Sticker | iBUYPOWER (Holo) | Katowice 2014')
  })

  it('ignores raw ids supplied as names and falls back to a readable label', () => {
    expect(
      itemDisplayName({
        display_name: 'crate-1234',
        name: 'inst_abcdef123456',
        sku: 'crate-1234',
      }),
    ).toBe('Container #1234')
    expect(
      itemDisplayName({
        display_name: 'skin-41061f8a5cc4_fn_normal',
        sku: 'skin-41061f8a5cc4_fn_normal',
        base_id: 'skin-41061f8a5cc4',
      }),
    ).toBe('Skin #41061f8a5cc4 (Factory New)')
  })

  it('falls back to base_id when sku is missing and handles empty input', () => {
    expect(itemDisplayName({ base_id: 'crate-4669' })).toBe('Container #4669')
    expect(itemDisplayName({})).toBe('Unknown item')
  })
})

describe('instance and stack references', () => {
  it('formats raw instance and stack ids as readable short references', () => {
    expect(instanceDisplayName('inst_ab12cd34ef56')).toBe('Instance #ab12cd34')
    expect(instanceDisplayName('')).toBe('Instance')
    expect(stackDisplayName('stk_00112233')).toBe('Stack #00112233')
    expect(stackDisplayName(null)).toBe('Stack')
  })
})

describe('canonical fallbacks for all catalog prefixes', () => {
  it('formats containers, keys, stickers, charms, pins, agents, patches and graffiti', () => {
    expect(skuDisplayName('crate-4669_stack')).toBe('Container #4669')
    expect(skuDisplayName('key-1389_stack')).toBe('Key #1389')
    expect(skuDisplayName('sticker-49_stack')).toBe('Sticker #49')
    expect(skuDisplayName('collectible-874_stack')).toBe('Collectible #874')
    expect(skuDisplayName('keychain-78_stack')).toBe('Charm #78')
    expect(skuDisplayName('pin-42_stack')).toBe('Pin #42')
    expect(skuDisplayName('agent-4619_stack')).toBe('Agent #4619')
    expect(skuDisplayName('patch-4562_stack')).toBe('Patch #4562')
    expect(skuDisplayName('graffiti-1653_stack')).toBe('Graffiti #1653')
    expect(skuDisplayName('music_kit-55_st_stack')).toBe('StatTrak™ Music Kit #55')
  })

  it('formats compound weapon and knife slugs without losing Valve casing', () => {
    expect(skuDisplayName('skin-ak-47-redline_ft_normal')).toBe('AK-47 | Redline (Field-Tested)')
    expect(skuDisplayName('skin-m4a4-howitzer_bs_normal')).toBe('M4A4 | Howitzer (Battle-Scarred)')
    expect(skuDisplayName('skin-usp-s-kill-confirmed_ft_stattrak')).toBe(
      'StatTrak™ USP-S | Kill Confirmed (Field-Tested)',
    )
    expect(skuDisplayName('skin-ssg-08-blood-in-the-water_mw_normal')).toBe(
      'SSG 08 | Blood In The Water (Minimal Wear)',
    )
    expect(skuDisplayName('skin-mp5-sd-whiteout_fn_normal')).toBe('MP5-SD | Whiteout (Factory New)')
    expect(skuDisplayName('skin-mac-10-neon-rider_ww_stattrak')).toBe(
      'StatTrak™ MAC-10 | Neon Rider (Well-Worn)',
    )
    expect(skuDisplayName('skin-desert-eagle-printstream_fn_souvenir')).toBe(
      'Souvenir Desert Eagle | Printstream (Factory New)',
    )
    expect(skuDisplayName('skin-butterfly-knife-doppler_fn_normal')).toBe(
      '★ Butterfly Knife | Doppler (Factory New)',
    )
    expect(skuDisplayName('skin-m9-bayonet-lore_mw_normal')).toBe(
      '★ M9 Bayonet | Lore (Minimal Wear)',
    )
  })

  it('preserves brand, player and event casing in sticker fallbacks', () => {
    expect(skuDisplayName('sticker-faze-clan-holo-katowice-2014')).toBe(
      'Sticker | FaZe Clan (Holo) | Katowice 2014',
    )
    expect(skuDisplayName('sticker-natus-vincere-gold-paris-2023')).toBe(
      'Sticker | Natus Vincere (Gold) | Paris 2023',
    )
    expect(skuDisplayName('sticker-team-vitality-paper-copenhagen-2024')).toBe(
      'Sticker | Team Vitality (Paper) | Copenhagen 2024',
    )
    expect(skuDisplayName('sticker-virtus-pro-holo-budapest-2025')).toBe(
      'Sticker | Virtus.pro (Holo) | Budapest 2025',
    )
  })

  it('never invents 2026 sticker series and preserves server series labels', () => {
    const fallback = skuDisplayName('sticker-zywoo-gold-budapest-2026')
    expect(fallback).toBe('Sticker | ZywOo (Gold) | Budapest 2026')
    expect(fallback).not.toMatch(/Legends|Challengers|Contenders/)

    for (const label of ['Autograph', 'Champion', 'Event', 'Ranked', 'Team']) {
      const display = `Sticker | ZywOo (${label}) | Budapest 2026`
      expect(itemDisplayName({ display_name: display, sku: 'sticker-zywoo-gold-budapest-2026' })).toBe(display)
    }
  })
})

describe('itemDisplayName candidate precedence', () => {
  it('uses market_hash_name, target_name and item_name when display_name is absent', () => {
    expect(
      itemDisplayName({
        market_hash_name: '★ StatTrak™ AK-47 | Redline (Field-Tested)',
        sku: 'skin-41061f8a5cc4_ft_stattrak',
      }),
    ).toBe('★ StatTrak™ AK-47 | Redline (Field-Tested)')
    expect(
      itemDisplayName({
        target_name: 'Sticker | iBUYPOWER (Holo) | Katowice 2014',
        sku: 'sticker-49_stack',
      }),
    ).toBe('Sticker | iBUYPOWER (Holo) | Katowice 2014')
    expect(
      itemDisplayName({
        item_name: 'AK-47 | Redline',
        sku: 'skin-41061f8a5cc4_ft_normal',
      }),
    ).toBe('AK-47 | Redline')
  })

  it('rejects raw ids in every candidate field and falls back to a readable label', () => {
    expect(
      itemDisplayName({
        display_name: 'inst_abcdef123456',
        market_hash_name: 'stk_00112233',
        name: 'skin-41061f8a5cc4_fn_normal',
        base_name: 'skin-41061f8a5cc4',
        sku: 'skin-41061f8a5cc4_fn_normal',
        base_id: 'skin-41061f8a5cc4',
      }),
    ).toBe('Skin #41061f8a5cc4 (Factory New)')
  })
})

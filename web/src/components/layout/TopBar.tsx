import { Link, useLocation } from 'react-router-dom'
import {
  Bell,
  Menu,
  Search,
  ShoppingBasket,
  ShoppingCart,
  Zap,
} from 'lucide-react'

import type { BootstrapResponse, MeResponse, WorldStatusResponse } from '../../api/types'
import { type ConnectionState } from '../../hooks/useEventStream'
import { cn } from '../../lib/cn'
import { routePrefetchHandlers } from '../../lib/routePrefetch'
import { Tooltip } from '../ui/Tooltip'
import { BalancePills } from './BalancePills'
import { ConnectionIndicator } from './ConnectionIndicator'
import { PRIMARY_NAV } from './nav'
import { ProfileMenu } from './ProfileMenu'
import { WorldClockSpeed } from './WorldClockSpeed'

export interface TopBarProps {
  bootstrap: BootstrapResponse | undefined
  status: WorldStatusResponse | undefined
  me: MeResponse | undefined
  worldTime: number
  connection: ConnectionState
  unreadCount: number
  basketCount: number
  vaultCartCount: number
  onOpenVaultCart: () => void
  onOpenNav: () => void
  onOpenPalette: () => void
  onOpenNotifications: () => void
  onOpenRedeem: () => void
  onOpenBasket: () => void
  onOpenReport: () => void
  onOpenInstantSell: () => void
}

export function TopBar({
  bootstrap,
  status,
  me,
  worldTime,
  connection,
  unreadCount,
  basketCount,
  vaultCartCount,
  onOpenVaultCart,
  onOpenNav,
  onOpenPalette,
  onOpenNotifications,
  onOpenRedeem,
  onOpenBasket,
  onOpenReport,
  onOpenInstantSell,
}: TopBarProps) {
  const location = useLocation()
  const isActive = (to: string) =>
    location.pathname === to || location.pathname.startsWith(`${to}/`)

  return (
    <div className="border-b border-line bg-canvas/95 backdrop-blur-xl">
      <div className="mx-auto flex h-[60px] max-w-[1720px] items-center gap-2 px-3 lg:gap-3 lg:px-5">
        <button
          type="button"
          aria-label="Open navigation menu"
          onClick={onOpenNav}
          className="flex size-9 shrink-0 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 hover:text-text xl:hidden"
        >
          <Menu className="size-4.5" />
        </button>

        <Link
          to="/market"
          aria-label="VAULT730 Market"
          {...routePrefetchHandlers('/market')}
          className="flex shrink-0 items-center gap-2"
        >
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-purple/35 bg-raised">
            <img src="/vault-mark.svg" alt="" className="size-6.5" />
          </span>
          <span className="hidden text-[16px] leading-none font-extrabold tracking-tight text-white sm:inline">
            VAULT<span className="text-lavender-dim">730</span>
          </span>
        </Link>

        <nav
          aria-label="Primary"
          className="ml-1 hidden min-w-0 flex-1 items-center overflow-x-auto scrollbar-none xl:flex"
        >
          {PRIMARY_NAV.map((item) => {
            const active = isActive(item.to)
            return (
              <Link
                key={item.to}
                to={item.to}
                aria-current={active ? 'page' : undefined}
                {...routePrefetchHandlers(item.to)}
                className={cn(
                  'relative rounded-lg px-1 py-1.5 text-[12px] font-medium whitespace-nowrap transition-colors',
                  active ? 'text-white' : 'text-text2 hover:text-white',
                )}
              >
                {item.label}
                {active && (
                  <span
                    aria-hidden
                    className="absolute inset-x-2.5 -bottom-0.5 h-0.5 rounded-full bg-lavender-dim"
                  />
                )}
              </Link>
            )
          })}
        </nav>

        <div className="ml-auto flex shrink-0 items-center gap-1.5 lg:gap-2">
          <button
            type="button"
            data-tour="instant-sell"
            onClick={onOpenInstantSell}
            className="inline-flex h-9 items-center gap-1 rounded-[9px] bg-gradient-to-r from-[#a4ffc0] via-[#7dffaa] to-mint px-2.5 text-xs font-black tracking-tight text-[#08150d] uppercase italic shadow-[0_8px_20px_-12px_rgba(38,255,133,0.85)] transition-all hover:brightness-105 sm:px-3.5"
          >
            <Zap className="size-4 fill-current" aria-hidden />
            <span className="hidden sm:inline">Instant Sell</span>
            <span className="sr-only sm:hidden">Instant Sell</span>
          </button>

          <button
            type="button"
            data-tour="search"
            onClick={onOpenPalette}
            className="hidden size-8 items-center justify-center gap-2 rounded-full border border-line bg-raised/60 px-0 text-left text-[11px] text-text3 transition-colors hover:border-line-strong hover:text-text2 2xl:inline-flex 2xl:w-auto 2xl:justify-start 2xl:px-3"
            aria-label="Open command palette"
          >
            <Search className="size-3.5 shrink-0" aria-hidden />
            <span className="hidden 2xl:inline">Search skins…</span>
            <kbd className="num hidden rounded border border-line bg-surface px-1 text-[9px] text-text3 2xl:inline">
              ⌘K
            </kbd>
          </button>

          <span className="hidden h-8 items-center rounded-full border border-line bg-raised/60 px-2 text-[10px] font-semibold tracking-wide text-text3 2xl:inline-flex">
            USD $
          </span>

          <div className="hidden lg:flex">
            <WorldClockSpeed bootstrap={bootstrap} status={status} worldTime={worldTime} />
          </div>

          <div className="hidden md:flex" data-tour="balances">
            <BalancePills me={me} onRedeem={onOpenRedeem} compact />
          </div>

          <div className="hidden shrink-0 items-center 2xl:flex">
            <ConnectionIndicator
              connection={connection}
              catchingUp={Boolean(status?.catching_up)}
              compact
            />
          </div>

          <Tooltip content="VAULT730 cart — revalidated checkout and buyback storefront">
            <button
              type="button"
              onClick={onOpenVaultCart}
              className="relative inline-flex size-8 items-center justify-center rounded-full border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/50 hover:text-lavender"
            >
              <ShoppingCart className="size-4" aria-hidden />
              <span className="sr-only">
                Open VAULT730 cart{vaultCartCount > 0 ? ` (${vaultCartCount} units)` : ''}
              </span>
              {vaultCartCount > 0 && (
                <span
                  aria-hidden
                  className="num absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-[#7059e8] px-1 text-[10px] leading-none font-bold text-white"
                >
                  {vaultCartCount > 99 ? '99+' : vaultCartCount}
                </span>
              )}
            </button>
          </Tooltip>

          <Tooltip content="Market basket — preview and execute ordered legs">
            <button
              type="button"
              onClick={onOpenBasket}
              className="relative inline-flex size-8 items-center justify-center rounded-full border border-line bg-raised/70 text-text2 transition-colors hover:border-lavender-dim/50 hover:text-lavender"
            >
              <ShoppingBasket className="size-4" aria-hidden />
              <span className="sr-only">
                Open basket{basketCount > 0 ? ` (${basketCount} legs)` : ''}
              </span>
              {basketCount > 0 && (
                <span
                  aria-hidden
                  className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-lavender text-[9px] font-bold text-[#100f14]"
                >
                  {basketCount}
                </span>
              )}
            </button>
          </Tooltip>

          <button
            type="button"
            onClick={onOpenNotifications}
            className="relative inline-flex size-8 items-center justify-center rounded-full border border-line bg-raised/70 text-text2 transition-colors hover:border-lavender-dim/50 hover:text-lavender"
          >
            <Bell className="size-4" aria-hidden />
            <span className="sr-only">
              Notifications{unreadCount > 0 ? ` (${unreadCount} unread)` : ''}
            </span>
            {unreadCount > 0 && (
              <span
                aria-hidden
                className="num absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-[#7059e8] px-1 text-[10px] leading-none font-bold text-white"
              >
                {unreadCount > 9 ? '9+' : unreadCount}
              </span>
            )}
          </button>

          {me && (
            <ProfileMenu me={me} onOpenRedeem={onOpenRedeem} onOpenReport={onOpenReport} />
          )}
        </div>
      </div>
    </div>
  )
}

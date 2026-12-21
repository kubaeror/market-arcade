import { type ReactNode, useEffect, useRef, useState } from 'react'
import { Link, useLocation, useNavigate } from 'react-router-dom'
import {
  Bell,
  BookOpen,
  Briefcase,
  Clock3,
  Compass,
  CreditCard,
  Gift,
  LogOut,
  Menu,
  Repeat,
  Search,
  ShoppingBasket,
  ShoppingCart,
  TerminalSquare,
  Zap,
} from 'lucide-react'

import type { BootstrapResponse, MeResponse, WorldStatusResponse } from '../../api/types'
import { errorMessage } from '../../api/client'
import { useLeaveSession } from '../../hooks/queries'
import { type ConnectionState } from '../../hooks/useEventStream'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { readString } from '../../lib/storage'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { BalancePills } from './BalancePills'
import { ConnectionIndicator } from './ConnectionIndicator'
import { PRIMARY_NAV } from './nav'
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

        <Link to="/market" aria-label="VAULT730 Market" className="flex shrink-0 items-center gap-2">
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
            onClick={onOpenInstantSell}
            className="inline-flex h-9 items-center gap-1 rounded-[9px] bg-gradient-to-r from-[#a4ffc0] via-[#7dffaa] to-mint px-2.5 text-xs font-black tracking-tight text-[#08150d] uppercase italic shadow-[0_8px_20px_-12px_rgba(38,255,133,0.85)] transition-all hover:brightness-105 sm:px-3.5"
          >
            <Zap className="size-4 fill-current" aria-hidden />
            <span className="hidden sm:inline">Instant Sell</span>
            <span className="sr-only sm:hidden">Instant Sell</span>
          </button>

          <button
            type="button"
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

          <div className="hidden md:flex">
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
                  className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-purple px-1 text-[9px] font-bold text-white"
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
                className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-purple px-1 text-[9px] font-bold text-white"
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

function ProfileMenu({
  me,
  onOpenRedeem,
  onOpenReport,
}: {
  me: MeResponse
  onOpenRedeem: () => void
  onOpenReport: () => void
}) {
  const [open, setOpen] = useState(false)
  const menuRef = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const leave = useLeaveSession()
  const toast = useToast()
  const operatorKey = open ? readString('vault_operator_key', 'session') : null

  useEffect(() => {
    if (!open) {
      return
    }
    const onDown = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) {
        setOpen(false)
      }
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false)
      }
    }
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    const raf = window.requestAnimationFrame(() => {
      menuRef.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus()
    })
    return () => {
      window.cancelAnimationFrame(raf)
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  const go = (to: string) => {
    setOpen(false)
    navigate(to)
  }

  const handleLeave = () => {
    setOpen(false)
    leave.mutate(undefined, {
      onSuccess: () => {
        toast.info('Session ended. The world is paused at x1.', 'Left session')
        navigate('/profiles')
      },
      onError: (error) => toast.error(errorMessage(error), 'Could not leave session'),
    })
  }

  return (
    <div className="relative" ref={menuRef}>
      <button
        type="button"
        onClick={() => setOpen((value) => !value)}
        aria-haspopup="menu"
        aria-expanded={open}
        className="flex h-8 items-center gap-1.5 rounded-full border border-line bg-raised/70 py-0.5 pr-2 pl-0.5 transition-colors hover:border-purple/50"
      >
        <span className="sr-only">Profile menu for {me.name}</span>
        <span
          className="flex size-7 items-center justify-center rounded-full text-[11px] font-bold text-white"
          style={{ backgroundColor: me.avatar.color }}
          aria-hidden
        >
          {me.avatar.initials}
        </span>
        <span
          className="hidden max-w-[96px] truncate text-xs font-medium text-text 2xl:inline"
          aria-hidden
        >
          {me.name}
        </span>
      </button>
      {open && (
        <div
          role="menu"
          aria-label="Profile menu"
          onKeyDown={(event) => {
            if (
              event.key !== 'ArrowDown' &&
              event.key !== 'ArrowUp' &&
              event.key !== 'Home' &&
              event.key !== 'End'
            ) {
              return
            }
            const items = Array.from(
              menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [],
            ).filter((node) => !(node as HTMLButtonElement).disabled)
            if (items.length === 0) {
              return
            }
            event.preventDefault()
            const current = items.indexOf(document.activeElement as HTMLElement)
            const next =
              event.key === 'Home'
                ? 0
                : event.key === 'End'
                  ? items.length - 1
                  : (current + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
            items[next]?.focus()
          }}
          className="absolute top-full right-0 z-50 mt-2 w-64 animate-slide-up rounded-card border border-line-strong bg-[#221f2c] p-1.5 shadow-pop"
        >
          <div className="mb-1 flex items-center gap-3 rounded-lg bg-raised/60 px-2.5 py-2">
            <span
              className="flex size-9 items-center justify-center rounded-full text-xs font-bold text-white"
              style={{ backgroundColor: me.avatar.color }}
              aria-hidden
            >
              {me.avatar.initials}
            </span>
            <div className="min-w-0">
              <p className="truncate text-xs font-semibold text-text">{me.name}</p>
              <p className="num text-[10px] text-text3">
                Net worth <span className="text-lavender-dim">{formatUsd(me.net_worth_cents)}</span>
              </p>
            </div>
          </div>
          <MenuButton icon={<CreditCard className="size-3.5" />} onClick={() => go('/credit')}>
            Credit / Lombard
          </MenuButton>
          <MenuButton icon={<Briefcase className="size-3.5" />} onClick={() => go('/office')}>
            Office
          </MenuButton>
          <MenuButton icon={<BookOpen className="size-3.5" />} onClick={() => go('/journal')}>
            Journal
          </MenuButton>
          <MenuButton
            icon={<Clock3 className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              onOpenReport()
            }}
          >
            Offline report
          </MenuButton>
          <MenuButton
            icon={<Compass className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              window.dispatchEvent(new CustomEvent('vault:open-onboarding'))
            }}
          >
            Onboarding guide
          </MenuButton>
          <MenuButton
            icon={<Gift className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              onOpenRedeem()
            }}
          >
            Redeem code
          </MenuButton>
          <div className="my-1 h-px bg-line" />
          <MenuButton icon={<Repeat className="size-3.5" />} onClick={() => go('/profiles')}>
            Switch profile
          </MenuButton>
          {operatorKey && (
            <MenuButton
              icon={<TerminalSquare className="size-3.5" />}
              onClick={() => go('/operator')}
            >
              Control Center
            </MenuButton>
          )}
          <div className="my-1 h-px bg-line" />
          <MenuButton icon={<LogOut className="size-3.5" />} tone="loss" onClick={handleLeave}>
            {leave.isPending ? 'Leaving…' : 'Leave session'}
          </MenuButton>
        </div>
      )}
    </div>
  )
}

function MenuButton({
  icon,
  children,
  onClick,
  tone = 'default',
}: {
  icon: ReactNode
  children: ReactNode
  onClick: () => void
  tone?: 'default' | 'loss'
}) {
  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      className={cn(
        'flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs transition-colors',
        tone === 'loss' ? 'text-loss hover:bg-loss/10' : 'text-text2 hover:bg-white/5 hover:text-text',
      )}
    >
      {icon}
      {children}
    </button>
  )
}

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
}: TopBarProps) {
  const location = useLocation()
  const isActive = (to: string) =>
    location.pathname === to || location.pathname.startsWith(`${to}/`)

  return (
    <div className="border-b border-line bg-[#0d1117]/95 backdrop-blur-xl">
      <div className="mx-auto flex max-w-[1720px] flex-col gap-2 px-4 py-2 lg:flex-row lg:items-center lg:gap-3 lg:px-6">
        <div className="flex min-h-10 min-w-0 items-center gap-2 lg:min-h-12 lg:flex-1">
          <button
            type="button"
            aria-label="Open navigation menu"
            onClick={onOpenNav}
            className="flex size-9 shrink-0 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 hover:text-text xl:hidden"
          >
            <Menu className="size-4.5" />
          </button>

          <Link to="/market" className="flex shrink-0 items-center gap-2.5">
            <span className="relative flex size-9 items-center justify-center rounded-[11px] border border-gold/35 bg-gradient-to-br from-[#1b2029] to-[#0b0e12] shadow-[0_0_24px_-8px_rgba(245,196,81,0.6)]">
              <img src="/vault-mark.svg" alt="" className="size-7" />
            </span>
            <span className="leading-none">
              <span className="block font-display text-[17px] font-bold tracking-tight text-text">
                VAULT<span className="text-gold">730</span>
              </span>
              <span className="mt-0.5 hidden text-[9px] tracking-[0.2em] text-text3 uppercase sm:block">
                Skin market terminal
              </span>
            </span>
          </Link>

          <nav
            aria-label="Primary"
            className="hidden min-w-0 flex-1 items-center gap-0.5 overflow-x-auto scrollbar-none xl:flex"
          >
            {PRIMARY_NAV.map((item) => {
              const active = isActive(item.to)
              return (
                <Link
                  key={item.to}
                  to={item.to}
                  aria-current={active ? 'page' : undefined}
                  className={cn(
                    'relative rounded-lg px-2.5 py-2 font-display text-[12.5px] font-semibold whitespace-nowrap transition-colors',
                    active
                      ? item.tone === 'vault'
                        ? 'bg-gold/10 text-gold'
                        : 'bg-cyan/10 text-cyan'
                      : 'text-text2 hover:bg-white/5 hover:text-text',
                  )}
                >
                  {item.label}
                  {active && (
                    <span
                      aria-hidden
                      className={cn(
                        'absolute inset-x-2.5 -bottom-[9px] h-0.5 rounded-full',
                        item.tone === 'vault' ? 'bg-gold' : 'bg-cyan',
                      )}
                    />
                  )}
                </Link>
              )
            })}
          </nav>

          <button
            type="button"
            onClick={onOpenPalette}
            className="ml-auto hidden h-9 shrink-0 items-center gap-2 rounded-control border border-line bg-bg/60 px-3 text-left text-xs text-text3 transition-colors hover:border-line-strong hover:text-text2 lg:inline-flex lg:w-36 xl:ml-0 xl:w-40"
          >
            <Search className="size-3.5 shrink-0" aria-hidden />
            <span className="flex-1 truncate">Search skins…</span>
            <kbd className="num hidden rounded border border-line bg-raised px-1 text-[10px] text-text3 xl:inline">
              ⌘K
            </kbd>
          </button>

          <div className="hidden shrink-0 items-center lg:flex">
            <ConnectionIndicator
              connection={connection}
              catchingUp={Boolean(status?.catching_up)}
              compact
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5 lg:flex-nowrap lg:gap-2">
          <div className="hidden md:block">
            <WorldClockSpeed bootstrap={bootstrap} status={status} worldTime={worldTime} />
          </div>

          <BalancePills me={me} onRedeem={onOpenRedeem} />

          <Tooltip content="VAULT730 cart — revalidated checkout and buyback storefront">
            <button
              type="button"
              onClick={onOpenVaultCart}
              className="relative inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/60 text-text2 transition-colors hover:border-gold/40 hover:text-gold"
            >
              <ShoppingCart className="size-4" aria-hidden />
              <span className="sr-only">
                Open VAULT730 cart{vaultCartCount > 0 ? ` (${vaultCartCount} units)` : ''}
              </span>
              {vaultCartCount > 0 && (
                <span
                  aria-hidden
                  className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-gold px-1 text-[9px] font-bold text-[#1a1405]"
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
              className="relative inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/60 text-text2 transition-colors hover:border-cyan/40 hover:text-cyan"
            >
              <ShoppingBasket className="size-4" aria-hidden />
              <span className="sr-only">
                Open basket{basketCount > 0 ? ` (${basketCount} legs)` : ''}
              </span>
              {basketCount > 0 && (
                <span
                  aria-hidden
                  className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-cyan px-1 text-[9px] font-bold text-[#04211f]"
                >
                  {basketCount}
                </span>
              )}
            </button>
          </Tooltip>

          <button
            type="button"
            onClick={onOpenNotifications}
            className="relative inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/60 text-text2 transition-colors hover:border-gold/40 hover:text-gold"
          >
            <Bell className="size-4" aria-hidden />
            <span className="sr-only">
              Notifications{unreadCount > 0 ? ` (${unreadCount} unread)` : ''}
            </span>
            {unreadCount > 0 && (
              <span
                aria-hidden
                className="num absolute -top-1 -right-1 flex size-4 min-w-4 items-center justify-center rounded-full bg-gold px-1 text-[9px] font-bold text-[#1a1405]"
              >
                {unreadCount > 9 ? '9+' : unreadCount}
              </span>
            )}
          </button>

          {me && (
            <ProfileMenu
              me={me}
              onOpenRedeem={onOpenRedeem}
              onOpenReport={onOpenReport}
            />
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
        className="flex items-center gap-2 rounded-full border border-line bg-raised/70 py-1 pr-2 pl-1 transition-colors hover:border-gold/40"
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
          className="hidden max-w-[96px] truncate text-xs font-medium text-text lg:inline"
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
            if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp' && event.key !== 'Home' && event.key !== 'End') {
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
          className="absolute top-full right-0 z-50 mt-2 w-64 animate-slide-up rounded-card border border-line-strong bg-[#12171f] p-1.5 shadow-pop"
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
              <p className="truncate font-display text-xs font-semibold text-text">{me.name}</p>
              <p className="num text-[10px] text-text3">
                Net worth <span className="text-gold">{formatUsd(me.net_worth_cents)}</span>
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
          <MenuButton
            icon={<LogOut className="size-3.5" />}
            tone="loss"
            onClick={handleLeave}
          >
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

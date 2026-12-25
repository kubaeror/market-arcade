import { Link } from 'react-router-dom'
import { ArrowLeft, KeyRound, Package, RotateCcw } from 'lucide-react'

import { CONTAINER_SORTS, type ContainerSort } from '../../lib/containers'
import { formatQty } from '../../lib/format'
import { PageHeader } from '../layout/PageHeader'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

/** Container Bay breadcrumb, title/search/sort toolbar and supply summary strip. */
export function ContainerBayHeader({
  search,
  onSearchChange,
  sort,
  onSortChange,
  fetching,
  onRefresh,
  focusSku,
  onClearFocus,
  totalContainers,
  totalOpenable,
  keylessContainers,
  keySkusMissing,
}: {
  search: string
  onSearchChange: (value: string) => void
  sort: ContainerSort
  onSortChange: (sort: ContainerSort) => void
  fetching: boolean
  onRefresh: () => void
  focusSku: string
  onClearFocus: () => void
  totalContainers: number
  totalOpenable: number
  keylessContainers: number
  keySkusMissing: number
}) {
  return (
    <>
      <nav
        aria-label="Breadcrumb"
        className="flex flex-wrap items-center gap-1.5 text-micro text-text3"
      >
        <Link
          to="/inventory"
          className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Inventory
        </Link>
        <span aria-hidden>·</span>
        <span className="text-text2">Container Bay</span>
      </nav>

      <PageHeader
        icon={<Package className="size-5" aria-hidden />}
        eyebrow="Inventory · Cases · capsules · packages"
        title="Container Bay"
        subtitle="Every owned container in one place — matching keys, openable count and current-FVM EV. Open singly or in bulk with a full odds preview."
        badges={
          fetching ? (
            <Badge tone="info" dot>
              Syncing supply…
            </Badge>
          ) : undefined
        }
        actions={
          <>
            <SearchInput
              value={search}
              onChange={onSearchChange}
              placeholder="Search containers or keys…"
              inputSize="sm"
              containerClassName="w-60"
            />
            <label className="flex items-center gap-1.5 text-micro text-text3">
              <span className="hidden sm:inline">Sort</span>
              <Select
                aria-label="Sort containers"
                size="sm"
                value={sort}
                onChange={(value) => onSortChange(value as ContainerSort)}
                options={CONTAINER_SORTS}
                containerClassName="w-40"
              />
            </label>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void onRefresh()}
              leftIcon={<RotateCcw className="size-3.5" />}
            >
              Refresh
            </Button>
          </>
        }
      />

      <div className="flex flex-wrap items-center gap-2 rounded-card border border-line bg-surface/70 px-3 py-2 text-micro text-text3">
        <span className="inline-flex items-center gap-1.5">
          <Package className="size-3.5 text-lavender" aria-hidden /> Containers owned{' '}
          <span className="num font-semibold text-text">{formatQty(totalContainers)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span>
          Openable now <span className="num font-semibold text-lavender">{formatQty(totalOpenable)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span>
          Keyless <span className="num font-semibold text-lavender-dim">{formatQty(keylessContainers)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span className="inline-flex items-center gap-1">
          <KeyRound className="size-3.5 text-warn" aria-hidden /> Stacks needing keys{' '}
          <span className="num font-semibold text-warn">{keySkusMissing}</span>
        </span>
        {focusSku && (
          <span className="ml-auto inline-flex items-center gap-1.5 rounded-full border border-lavender/30 bg-lavender/10 px-2 py-0.5 text-micro text-lavender">
            Focus: <span className="num">{focusSku}</span>
            <button
              type="button"
              onClick={() => onClearFocus()}
              className="font-semibold underline"
            >
              Clear
            </button>
          </span>
        )}
      </div>
    </>
  )
}

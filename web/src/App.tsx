import { version as webVersion } from '../package.json'
import {
  CaretRight,
  ClockCounterClockwise,
  Cloud,
  Devices,
  FilmStrip,
  Folders,
  GearSix,
  HardDrives,
  ImageSquare,
  Images,
  LockKey,
  Moon,
  MagnifyingGlass,
  MusicNotes,
  Notebook,
  ShareNetwork,
  SidebarSimple,
  SignOut,
  Star,
  Sun,
  Trash,
  X,
} from '@phosphor-icons/react'
import type { Icon } from '@phosphor-icons/react'
import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/api'
import { IconAction } from '@/components/IconAction'
import { LanguageSwitch } from '@/components/LanguageSwitch'
import { UserAvatar } from '@/components/UserAvatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Progress } from '@/components/ui/progress'
import { Spinner } from '@/components/ui/spinner'
import { Toaster } from '@/components/ui/sonner'
import { TooltipProvider } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { connectServerEvents } from '@/lib/server-events'
import { t, useLocale, type MessageKey } from '@/i18n'
import type {
  ImagebedSettingsView,
  StorageBackend,
  StorageSettingsView,
  User,
} from '@/types'
import { formatBytes } from '@/utils'
import { AuthScreen } from '@/views/AuthScreen'
import { DevicesView } from '@/views/DevicesView'
import { FilesView } from '@/views/FilesView'
import { GalleryView } from '@/views/GalleryView'
import { ImagebedView } from '@/views/ImagebedView'
import { NodeLibraryView } from '@/views/NodeLibraryView'
import { PublicShare } from '@/views/PublicShare'
import { SettingsView } from '@/views/SettingsView'
import { SharesView } from '@/views/SharesView'
import { SnippetsView } from '@/views/SnippetsView'
import { TrashView } from '@/views/TrashView'
import { VaultView } from '@/views/VaultView'

type ViewKey =
  | 'files'
  | 'recent'
  | 'favorites'
  | 'search'
  | 'gallery'
  | 'videos'
  | 'music'
  | 'snippets'
  | 'imagebed'
  | 'vault'
  | 'shares'
  | 'trash'
  | 'devices'
  | 'settings'

interface NavItem {
  key: ViewKey
  label: MessageKey
  icon: Icon
  group: MessageKey
  nested?: boolean
}

const NAV_ITEMS: NavItem[] = [
  { key: 'files', label: 'app.mySpace', icon: Folders, group: 'app.workspace' },
  { key: 'recent', label: 'app.recent', icon: ClockCounterClockwise, group: 'app.workspace' },
  { key: 'favorites', label: 'app.favorites', icon: Star, group: 'app.workspace' },
  { key: 'search', label: 'app.search', icon: MagnifyingGlass, group: 'app.workspace' },
  { key: 'gallery', label: 'app.photos', icon: Images, group: 'app.workspace', nested: true },
  { key: 'videos', label: 'app.videos', icon: FilmStrip, group: 'app.workspace', nested: true },
  { key: 'music', label: 'app.music', icon: MusicNotes, group: 'app.workspace', nested: true },
  { key: 'snippets', label: 'app.documents', icon: Notebook, group: 'app.workspace', nested: true },
  { key: 'imagebed', label: 'app.imageBed', icon: ImageSquare, group: 'app.workspace', nested: true },
  { key: 'vault', label: 'app.vault', icon: LockKey, group: 'app.workspace', nested: true },
  { key: 'shares', label: 'app.shares', icon: ShareNetwork, group: 'app.manageSync' },
  { key: 'trash', label: 'app.trash', icon: Trash, group: 'app.manageSync' },
  { key: 'devices', label: 'app.devicesSync', icon: Devices, group: 'app.manageSync' },
  { key: 'settings', label: 'app.settings', icon: GearSix, group: 'app.manageSync' },
]

const VIEW_TITLES: Record<ViewKey, MessageKey> = {
  files: 'app.mySpace',
  recent: 'app.recent',
  favorites: 'app.favorites',
  search: 'app.search',
  gallery: 'app.photos',
  videos: 'app.videos',
  music: 'app.music',
  snippets: 'app.documents',
  imagebed: 'app.imageBed',
  vault: 'app.vault',
  shares: 'app.shares',
  trash: 'app.trash',
  devices: 'app.devicesSync',
  settings: 'app.settings',
}

function workspaceRoute(path: string): { view: ViewKey; folderId: string | null } {
  const match = path.match(/^\/files\/([\w-]+)\/?$/)
  if (match) return { view: 'files', folderId: match[1] }
  const view = NAV_ITEMS.find((item) => path.replace(/\/$/, '') === `/${item.key}`)?.key
  return { view: view ?? 'files', folderId: null }
}

function notify(message: string, tone: 'success' | 'error' = 'success') {
  if (tone === 'error') toast.error(message)
  else toast.success(message)
}

export default function App() {
  useLocale()
  const shareMatch = window.location.pathname.match(/^\/s\/([^/]+)\/?$/)
  if (shareMatch) {
    return (
      <TooltipProvider delayDuration={300}>
        <PublicShare token={decodeURIComponent(shareMatch[1])} />
      </TooltipProvider>
    )
  }
  return <WorkbenchApp />
}

function WorkbenchApp() {
  const [user, setUser] = useState<User | null>(null)
  const [checking, setChecking] = useState(true)
  const [path, setPath] = useState(() => window.location.pathname)
  const { view: active, folderId } = workspaceRoute(path)
  const [sidebarOpen, setSidebarOpen] = useState(false)
  const [storageBackend, setStorageBackend] = useState<StorageBackend>('local')
  const [imagebedEnabled, setImagebedEnabled] = useState<boolean | null>(null)
  const [theme, setTheme] = useState<'light' | 'dark'>(
    document.documentElement.classList.contains('dark') ? 'dark' : 'light',
  )

  useEffect(() => {
    const syncLocation = () => setPath(window.location.pathname)
    window.addEventListener('popstate', syncLocation)
    return () => window.removeEventListener('popstate', syncLocation)
  }, [])

  const navigate = useCallback((next: string, replace = false) => {
    if (window.location.pathname !== next) {
      if (replace) window.history.replaceState(null, '', next)
      else window.history.pushState(null, '', next)
    }
    setPath(next)
  }, [])

  const navigateFolder = useCallback((id: string | null, replace = false) => {
    navigate(id ? `/files/${encodeURIComponent(id)}` : '/files', replace)
  }, [navigate])

  useEffect(() => {
    api.get<{ kind: string; user?: User }>('/auth/me')
      .then((result) => {
        if (result.kind === 'user' && result.user) setUser(result.user)
      })
      .catch((cause) => {
        if (!(cause instanceof ApiError) || cause.status !== 401) {
          console.error(cause)
        }
      })
      .finally(() => setChecking(false))
  }, [])

  useEffect(() => {
    if (!user) return
    api.get<StorageSettingsView>('/admin/settings/storage')
      .then((result) => setStorageBackend(result.backend))
      .catch((cause) => console.error(cause))
    api.get<ImagebedSettingsView>('/admin/settings/imagebed')
      .then((result) => setImagebedEnabled(result.enabled))
      .catch((cause) => console.error(cause))
  }, [user])

  useEffect(() => {
    if (!user) return
    return connectServerEvents(user.id)
  }, [user?.id])

  useEffect(() => {
    if (user && imagebedEnabled === false && active === 'imagebed') navigate('/files', true)
  }, [active, imagebedEnabled, navigate, user])

  function toggleTheme() {
    const next = theme === 'light' ? 'dark' : 'light'
    setTheme(next)
    document.documentElement.classList.toggle('dark', next === 'dark')
    localStorage.setItem('rdrive-theme', next)
  }

  async function logout() {
    try {
      await api.post('/auth/logout')
    } finally {
      setImagebedEnabled(null)
      setUser(null)
    }
  }

  if (checking) {
    return (
      <div className="flex h-dvh items-center justify-center bg-shell">
        <div className="flex flex-col items-center gap-3 text-sm text-muted-foreground">
          <span className="grid size-11 place-items-center rounded-2xl bg-primary text-primary-foreground shadow-sm">
            <Cloud weight="fill" size={24} />
          </span>
          <span className="flex items-center gap-2">
            <Spinner />
            {[' ', t('app.openingRdrive'), ' ']}</span>
        </div>
      </div>
    )
  }
  if (!user) return <AuthScreen onAuthenticated={setUser} />

  const used = user.used_bytes + user.reserved_bytes
  const percent = Math.min(100, Math.round((used / Math.max(1, user.quota_bytes)) * 100))
  const groups = Array.from(new Set(NAV_ITEMS.map((item) => item.group)))

  return (
    <TooltipProvider delayDuration={300}>
      <div className="flex h-dvh overflow-hidden bg-shell text-foreground">
        <aside
          className={cn(
            'fixed inset-y-0 left-0 z-40 flex w-[246px] flex-col bg-shell transition-transform duration-200 ease-out lg:static lg:translate-x-0',
            sidebarOpen ? 'translate-x-0' : '-translate-x-full',
          )}
        >
          <div className="flex h-[60px] shrink-0 items-center justify-between px-5">
            <a
              href="/"
              aria-label={t('app.backToHome')}
              className="flex items-center gap-2.5 rounded-lg transition-opacity hover:opacity-80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring"
              onClick={(event) => {
                if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
                event.preventDefault()
                navigate('/')
                setSidebarOpen(false)
              }}
            >
              <span className="grid size-8 place-items-center rounded-[10px] bg-primary text-primary-foreground shadow-sm">
                <Cloud weight="fill" size={19} />
              </span>
              <span className="text-[18px] font-semibold tracking-[-0.02em]">RDrive</span>
              <Badge variant="secondary" className="h-4 px-1.5 text-[10px] text-muted-foreground">
                v{webVersion}
              </Badge>
            </a>
            <IconAction label={t('app.closeNavigation')} className="lg:hidden" onClick={() => setSidebarOpen(false)}>
              <X />
            </IconAction>
          </div>

          <nav className="scrollbar-subtle flex-1 overflow-y-auto px-3 pb-3 pt-2">
            {groups.map((group) => (
              <div key={group} className="mb-5">
                <div className="mb-1.5 px-3 text-[11px] font-medium tracking-wide text-muted-foreground">
                  {t(group)}
                </div>
                <div className="flex flex-col gap-0.5">
                  {NAV_ITEMS.filter(
                    (item) =>
                      item.group === group && (item.key !== 'imagebed' || imagebedEnabled),
                  ).map((item) => {
                    const ItemIcon = item.icon
                    const selected = active === item.key
                    return (
                      <a
                        key={item.key}
                        href={`/${item.key}`}
                        aria-current={selected ? 'page' : undefined}
                        className={cn(
                          'flex h-10 items-center gap-3 rounded-full px-3.5 text-left text-sm transition-colors',
                          item.nested ? 'ml-3 w-[calc(100%-0.75rem)]' : 'w-full',
                          selected
                            ? 'bg-sidebar-accent font-medium text-sidebar-accent-foreground'
                            : 'text-sidebar-foreground/80 hover:bg-secondary hover:text-sidebar-foreground',
                        )}
                        onClick={(event) => {
                          if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
                          event.preventDefault()
                          navigate(`/${item.key}`)
                          setSidebarOpen(false)
                        }}
                      >
                        <ItemIcon weight={selected ? 'fill' : 'regular'} size={20} />
                        <span>{t(item.label)}</span>
                      </a>
                    )
                  })}
                </div>
              </div>
            ))}
          </nav>

          <div className="shrink-0 p-3 pt-1">
            <div className="rounded-xl border border-border bg-card p-3.5">
              <div className="mb-2 flex items-center justify-between text-xs">
                <span className="flex items-center gap-1.5 font-medium text-foreground/85">
                  <HardDrives weight="duotone" size={16} />
                  {[' ', t('app.storage'), ' ']}</span>
                <span className="text-muted-foreground">{percent}%</span>
              </div>
              <Progress value={percent} className="h-1.5" />
              <p className="mt-2 text-[11px] text-muted-foreground">
                {formatBytes(used)} / {formatBytes(user.quota_bytes)}
              </p>
              {user.reserved_bytes > 0 && (
                <p className="mt-0.5 text-[11px] text-muted-foreground">
                  {[' ', t('app.ofWhich'), ' ']}{formatBytes(user.reserved_bytes)} {[' ', t('app.isReservedForUploads'), ' ']}</p>
              )}
            </div>
          </div>
        </aside>

        {sidebarOpen && (
          <button
            type="button"
            className="fixed inset-0 z-30 bg-black/20 backdrop-blur-[2px] lg:hidden"
            aria-label={t('app.closeNavigationOverlay')}
            onClick={() => setSidebarOpen(false)}
          />
        )}

        <div className="flex min-w-0 flex-1 flex-col">
          <header className="flex h-[60px] shrink-0 items-center gap-2 px-3 md:px-4">
            <IconAction
              label={t('app.openNavigation')}
              size="icon"
              className="lg:hidden"
              onClick={() => setSidebarOpen(true)}
            >
              <SidebarSimple />
            </IconAction>
            <div className="hidden min-w-0 items-center gap-1.5 text-sm sm:flex">
              <span className="font-medium text-foreground/90">{t('app.workspace2')}</span>
              <CaretRight size={12} className="text-muted-foreground" />
              <span className="text-muted-foreground">{t(VIEW_TITLES[active])}</span>
            </div>
            <div className="flex-1" />
            <div className="hidden h-8 items-center gap-2 rounded-full border border-border bg-card px-3 text-xs text-muted-foreground md:flex">
              <span className="size-1.5 rounded-full bg-success" />
              {storageBackend === 's3' ? t('app.s3ObjectStorage') : t('app.localStorage')}
            </div>
            <IconAction label={theme === 'light' ? t('app.switchToDarkMode') : t('app.switchToLightMode')} onClick={toggleTheme}>
              {theme === 'light' ? <Moon /> : <Sun />}
            </IconAction>
            <LanguageSwitch />
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" className="h-9 gap-2 rounded-full px-1.5">
                  <UserAvatar user={user} size="sm" />
                  <span className="hidden max-w-28 truncate text-sm sm:inline">{user.username}</span>
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-56">
                <DropdownMenuGroup>
                  <DropdownMenuLabel className="font-normal">
                    <div className="flex flex-col gap-0.5">
                      <span className="text-sm font-medium">{user.username}</span>
                      <span className="text-xs text-muted-foreground">{t('app.ownerWorkspace')}</span>
                    </div>
                  </DropdownMenuLabel>
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuItem onSelect={() => navigate('/settings')}>
                    <GearSix data-icon="inline-start" />
                    {[' ', t('app.settings'), ' ']}</DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => void logout()}>
                    <SignOut data-icon="inline-start" />
                    {[' ', t('app.signOut'), ' ']}</DropdownMenuItem>
                </DropdownMenuGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </header>

          <main className="flex min-h-0 flex-1 flex-col px-2 pb-2 md:px-3 md:pb-3">
            {active === 'files' && <FilesView ownerId={user.id} folderId={folderId} onNavigateFolder={navigateFolder} notify={notify} />}
            {active === 'recent' && <NodeLibraryView mode="recent" onNavigateFolder={navigateFolder} notify={notify} />}
            {active === 'favorites' && <NodeLibraryView mode="favorites" onNavigateFolder={navigateFolder} notify={notify} />}
            {active === 'search' && <NodeLibraryView mode="search" onNavigateFolder={navigateFolder} notify={notify} />}
            {active === 'gallery' && <GalleryView ownerId={user.id} notify={notify} kind="photo" />}
            {active === 'videos' && <GalleryView ownerId={user.id} notify={notify} kind="video" />}
            {active === 'music' && <GalleryView ownerId={user.id} notify={notify} kind="music" />}
            {active === 'snippets' && <SnippetsView notify={notify} />}
            {active === 'imagebed' && imagebedEnabled && <ImagebedView notify={notify} />}
            {active === 'vault' && <VaultView ownerId={user.id} notify={notify} />}
            {active === 'shares' && <SharesView notify={notify} />}
            {active === 'trash' && <TrashView notify={notify} />}
            {active === 'devices' && <DevicesView notify={notify} />}
            {active === 'settings' && (
              <SettingsView
                user={user}
                onUserUpdated={setUser}
                notify={notify}
                onStorageChanged={(next) => setStorageBackend(next.backend)}
                onImagebedChanged={setImagebedEnabled}
              />
            )}
          </main>
        </div>

        <Toaster theme={theme} position="top-center" />
      </div>
    </TooltipProvider>
  )
}

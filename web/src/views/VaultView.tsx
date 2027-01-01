import { t } from '@/i18n'
import {
  FileBreadcrumbs,
  FileBrowser,
  useDirectory,
  useFileSelection,
  useFileViewMode,
  type Crumb,
} from '@/components/FileExplorer'
import {
  ArrowCounterClockwise,
  ArrowLeft,
  FolderOpen,
  FolderPlus,
  ListBullets,
  LockKey,
  LockSimple,
  MagnifyingGlass,
  ShieldCheck,
  SquaresFour,
  Trash,
  UploadSimple,
} from '@phosphor-icons/react'
import { useEffect, useState, type FormEvent } from 'react'
import { api, ApiError } from '@/api'
import { EmptyState } from '@/components/EmptyState'
import { IconAction } from '@/components/IconAction'
import { Modal } from '@/components/Modal'
import { Surface, ToolbarActions, ToolbarCard, ToolbarRow, ViewShell } from '@/components/Workspace'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { uploadDropHandlers } from '@/lib/upload-drop'
import { useFileUploader } from '@/lib/use-file-uploader'
import { useServerEvents } from '@/lib/server-events'
import type { Node, VaultStatus } from '@/types'
import { errorMessage, uploadSuccessMessage } from '@/utils'

interface VaultViewProps {
  ownerId: string
  notify: (message: string, tone?: 'success' | 'error') => void
}

export function VaultView({ ownerId, notify }: VaultViewProps) {
  const [status, setStatus] = useState<VaultStatus | null>(null)
  const [checking, setChecking] = useState(true)
  const [password, setPassword] = useState('')
  const [confirmPassword, setConfirmPassword] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [mode, setMode] = useState<'files' | 'trash'>('files')
  const [crumbs, setCrumbs] = useState<Crumb[]>([{ id: null, name: t('vault.vault') }])
  const [search, setSearch] = useState('')
  const [reload, setReload] = useState(0)
  const [viewMode, changeViewMode] = useFileViewMode('rdrive-vault-view-mode')
  const [newFolderOpen, setNewFolderOpen] = useState(false)
  const [newFolderName, setNewFolderName] = useState('')
  const [renameTarget, setRenameTarget] = useState<Node | null>(null)
  const [renameValue, setRenameValue] = useState('')
  const [busy, setBusy] = useState(false)
  const [purgeTarget, setPurgeTarget] = useState<Node[] | null>(null)
  const current = crumbs[crumbs.length - 1]

  useServerEvents(['node'], () => {
    setReload((value) => value + 1)
  }, 180, (event) => event.payload.space === 'private')

  useEffect(() => {
    let active = true
    api.get<VaultStatus>('/vault/status')
      .then((result) => {
        if (active) setStatus(result)
      })
      .catch((cause) => {
        if (active) notify(errorMessage(cause), 'error')
      })
      .finally(() => {
        if (active) setChecking(false)
      })
    return () => {
      active = false
    }
  }, [])

  const directory = useDirectory(
    !status?.unlocked ? null : mode === 'trash' ? '/vault/trash' : '/vault/nodes',
    current.id,
    search,
    reload,
    handleVaultError,
  )
  const selection = useFileSelection(directory.items, Boolean(status?.unlocked) && mode === 'files')
  const uploader = useFileUploader({
    ownerId,
    space: 'private',
    enabled: Boolean(status?.unlocked),
    parentId: current.id,
    basePath: '/vault/uploads',
    onUploaded: (file, result) => {
      notify(result
        ? uploadSuccessMessage(result, t('vault.savedToTheVault', [result.node.name]))
        : t('vault.skipped', [file.name]))
    },
    onError: (_file, cause) => {
      handleVaultError(cause)
      return false
    },
    onFinished: () => setReload((value) => value + 1),
  })

  function clearSensitiveState() {
    selection.clear()
    uploader.reset()
    setRenameTarget(null)
    setRenameValue('')
    setNewFolderOpen(false)
    setNewFolderName('')
    setPurgeTarget(null)
    setSearch('')
  }

  function handleVaultError(cause: unknown) {
    if (cause instanceof ApiError && cause.status === 401) {
      setStatus((previous) => (
        previous ? { ...previous, unlocked: false, expires_at: null } : previous
      ))
      setMode('files')
      setCrumbs([{ id: null, name: t('vault.vault') }])
      setPassword('')
      clearSensitiveState()
      notify(t('vault.vaultLockedEnterTheAccessPasswordAgain'), 'error')
      return
    }
    notify(errorMessage(cause), 'error')
  }

  async function submitPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!status) return
    if (!status.configured && password !== confirmPassword) {
      notify(t('vault.thePasswordsDoNotMatch'), 'error')
      return
    }
    if (password.length < 6) {
      notify(t('vault.theVaultPasswordMustBeAtLeast6Characters'), 'error')
      return
    }
    setSubmitting(true)
    try {
      await api.post(status.configured ? '/vault/unlock' : '/vault/setup', { password })
      setStatus({ configured: true, unlocked: true, expires_at: null })
      setPassword('')
      setConfirmPassword('')
      setMode('files')
      setCrumbs([{ id: null, name: t('vault.vault') }])
      setReload((value) => value + 1)
      notify(status.configured ? t('vault.vaultUnlocked') : t('vault.vaultCreated'))
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      setSubmitting(false)
    }
  }

  async function lock() {
    try {
      await api.post('/vault/lock')
    } catch {
      // Local state is cleared even if the grant already expired.
    }
    setStatus((previous) => (
      previous ? { ...previous, unlocked: false, expires_at: null } : previous
    ))
    setMode('files')
    setCrumbs([{ id: null, name: t('vault.vault') }])
    setPassword('')
    clearSensitiveState()
    notify(t('vault.vaultLocked'))
  }

  function openNode(node: Node) {
    if (node.kind !== 'folder') return
    selection.clear()
    setSearch('')
    setCrumbs([...crumbs, { id: node.id, name: node.name }])
  }

  function jumpTo(index: number) {
    selection.clear()
    setCrumbs(crumbs.slice(0, index + 1))
  }

  function beginRename(node: Node) {
    setRenameTarget(node)
    setRenameValue(node.name)
  }

  async function createFolder() {
    if (!newFolderName.trim()) return
    setBusy(true)
    try {
      await api.post<Node>('/vault/nodes/folders', {
        parent_id: current.id,
        name: newFolderName.trim(),
      })
      setNewFolderOpen(false)
      setNewFolderName('')
      setReload((value) => value + 1)
      notify(t('vault.folderCreated'))
    } catch (cause) {
      handleVaultError(cause)
    } finally {
      setBusy(false)
    }
  }

  async function rename() {
    if (!renameTarget || !renameValue.trim()) return
    setBusy(true)
    try {
      await api.patch<Node>(`/vault/nodes/${renameTarget.id}`, { name: renameValue.trim() })
      setRenameTarget(null)
      setReload((value) => value + 1)
      notify(t('vault.nameUpdated'))
    } catch (cause) {
      handleVaultError(cause)
    } finally {
      setBusy(false)
    }
  }

  async function removeSelected() {
    if (!selection.selected.size) return
    const ids = [...selection.selected]
    setBusy(true)
    try {
      await api.post('/vault/nodes/batch/trash', { ids })
      selection.clear()
      setReload((value) => value + 1)
      notify(t('vault.movedItemsToVaultTrash', [ids.length]))
    } catch (cause) {
      handleVaultError(cause)
    } finally {
      setBusy(false)
    }
  }

  async function moveToTrash(node: Node) {
    try {
      await api.delete(`/vault/nodes/${node.id}`)
      setReload((value) => value + 1)
      notify(t('vault.movedToVaultTrash'))
    } catch (cause) {
      handleVaultError(cause)
    }
  }

  async function restore(id: string) {
    try {
      await api.post('/vault/trash/restore', { ids: [id] })
      setReload((value) => value + 1)
      notify(t('vault.restoredToTheOriginalVaultLocation'))
    } catch (cause) {
      handleVaultError(cause)
    }
  }

  async function confirmPurge() {
    if (!purgeTarget?.length) return
    const ids = purgeTarget.map((node) => node.id)
    setBusy(true)
    try {
      await api.post('/vault/trash/purge', { ids })
      setPurgeTarget(null)
      setReload((value) => value + 1)
      notify(t('vault.permanentlyDeletedItems', [ids.length]))
    } catch (cause) {
      handleVaultError(cause)
    } finally {
      setBusy(false)
    }
  }

  if (checking) {
    return (
      <ViewShell>
        <Surface className="items-center justify-center">
          <span className="flex items-center gap-2 text-sm text-muted-foreground">
            <Spinner />
            {[' ', t('vault.checkingVault'), ' ']}</span>
        </Surface>
      </ViewShell>
    )
  }

  if (!status || !status.unlocked) {
    const configured = status?.configured ?? false
    return (
      <ViewShell>
        <Surface className="items-center justify-center">
          <form
            className="flex w-full max-w-sm flex-col items-center gap-5 px-6 py-10 text-center"
            onSubmit={(event) => void submitPassword(event)}
          >
            <span className="grid size-14 place-items-center rounded-2xl bg-primary text-primary-foreground shadow-sm">
              <LockKey weight="fill" size={28} />
            </span>
            <div className="flex flex-col gap-1.5">
              <h1 className="text-lg font-semibold">
                {configured ? t('vault.unlockVault') : t('vault.createVault')}
              </h1>
              <p className="text-sm leading-6 text-muted-foreground">
                {configured
                  ? t('vault.enterYourSeparateVaultPasswordToContinueItIsStoredIndependently')
                  : t('vault.setAPasswordSeparateFromYourSignInPasswordVaultFilesNeverAppear')}
              </p>
            </div>
            <FieldGroup className="w-full text-left">
              <Field>
                <FieldLabel htmlFor="vault-password">{t('vault.accessPassword')}</FieldLabel>
                <Input
                  id="vault-password"
                  type="password"
                  autoFocus
                  autoComplete={configured ? 'current-password' : 'new-password'}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                  placeholder={t('vault.atLeast6Characters')}
                />
              </Field>
              {!configured && (
                <Field>
                  <FieldLabel htmlFor="vault-confirm">{t('vault.confirmPassword')}</FieldLabel>
                  <Input
                    id="vault-confirm"
                    type="password"
                    autoComplete="new-password"
                    value={confirmPassword}
                    onChange={(event) => setConfirmPassword(event.target.value)}
                    placeholder={t('vault.reEnterAccessPassword')}
                  />
                </Field>
              )}
            </FieldGroup>
            <Button type="submit" className="w-full" disabled={submitting || !password}>
              {submitting ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <LockKey weight="fill" data-icon="inline-start" />
              )}
              {configured ? t('vault.unlock') : t('vault.createAndEnter')}
            </Button>
            <span className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
              <ShieldCheck className="text-primary" />
              {[' ', t('vault.argon2idHashUnlockGrantsAreValidFor30Minutes'), ' ']}</span>
          </form>
        </Surface>
      </ViewShell>
    )
  }

  const uploadDrop = uploadDropHandlers((files) => void uploader.uploadFiles(files))

  return (
    <ViewShell>
      <ToolbarRow>
        {mode === 'trash' ? (
          <ToolbarCard>
            <IconAction label={t('vault.backToVaultFiles')} onClick={() => setMode('files')}>
              <ArrowLeft />
            </IconAction>
            <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-destructive/10 text-destructive">
              <Trash weight="fill" size={18} />
            </span>
            <h1 className="shrink-0 text-sm font-semibold">{t('vault.vaultTrash')}</h1>
            <span className="truncate text-xs text-muted-foreground">
              {[' ', t('vault.visibleOnlyInThisSpaceAndRecoverableUntilPermanentlyDeleted'), ' ']}</span>
          </ToolbarCard>
        ) : (
          <FileBreadcrumbs
            crumbs={crumbs}
            onJump={jumpTo}
            rootLabel={t('vault.vault')}
            rootIcon={(
              <span className="ml-1 grid size-8 shrink-0 place-items-center rounded-lg bg-primary text-primary-foreground">
                <LockKey weight="fill" size={17} />
              </span>
            )}
          />
        )}

        <ToolbarActions className="max-w-full overflow-x-auto">
          {mode === 'files' && (
            <>
              {selection.selected.size > 0 && (
                <Button
                  variant="destructive"
                  size="sm"
                  onClick={() => void removeSelected()}
                  disabled={busy}
                >
                  <Trash data-icon="inline-start" />
                  <span className="hidden sm:inline">{[t('vault.delete'), ' ']}{selection.selected.size} {[' ', t('vault.items')]}</span>
                </Button>
              )}
              <div className="relative flex items-center">
                <MagnifyingGlass
                  size={15}
                  className="pointer-events-none absolute left-2.5 text-muted-foreground"
                />
                <Input
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                  placeholder={t('vault.searchVault')}
                  aria-label={t('vault.searchVault')}
                  className="h-8 w-28 border-0 bg-secondary pl-8 shadow-none focus-visible:ring-1 sm:w-40"
                />
              </div>
              <ToggleGroup
                type="single"
                value={viewMode}
                onValueChange={changeViewMode}
                variant="outline"
                size="sm"
                spacing={0}
                className="h-8 shrink-0"
                aria-label={t('vault.fileLayout')}
              >
                <ToggleGroupItem value="list" aria-label={t('vault.listView')} title={t('vault.listView')}>
                  <ListBullets />
                </ToggleGroupItem>
                <ToggleGroupItem value="grid" aria-label={t('vault.gridView')} title={t('vault.gridView')}>
                  <SquaresFour />
                </ToggleGroupItem>
              </ToggleGroup>
              <Button variant="ghost" size="sm" onClick={() => setNewFolderOpen(true)}>
                <FolderPlus data-icon="inline-start" />
                <span className="hidden md:inline">{t('vault.newFolder')}</span>
              </Button>
              <Button size="sm" onClick={() => uploader.openPicker()} {...uploadDrop}>
                <UploadSimple data-icon="inline-start" />
                <span className="hidden sm:inline">{t('vault.uploadFiles')}</span>
              </Button>
            </>
          )}
          {mode === 'files' ? (
            <Button variant="ghost" size="sm" onClick={() => setMode('trash')}>
              <Trash data-icon="inline-start" />
              <span className="hidden sm:inline">{t('vault.trash')}</span>
            </Button>
          ) : directory.items.length > 0 && (
            <Button
              variant="destructive"
              size="sm"
              disabled={busy}
              onClick={() => setPurgeTarget(directory.items)}
            >
              <Trash data-icon="inline-start" />
              <span className="hidden sm:inline">{t('vault.emptyTrash')}</span>
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={() => void lock()}>
            <LockSimple data-icon="inline-start" />
            <span className="hidden sm:inline">{t('vault.lock')}</span>
          </Button>
        </ToolbarActions>
      </ToolbarRow>

      <FileBrowser
        directory={directory}
        uploader={uploader}
        selection={selection}
        viewMode={mode === 'trash' ? 'list' : viewMode}
        onOpen={mode === 'files' ? openNode : undefined}
        actions={mode === 'trash' ? {
          onRestore: (node) => void restore(node.id),
          onPurge: (node) => setPurgeTarget([node]),
        } : {
          downloadBase: '/vault/nodes',
          onRename: beginRename,
          onTrash: (node) => void moveToTrash(node),
        }}
        uploadLabel={(name) => t('vault.savingToVault', [name])}
        footerNote={(
          <>
            <ShieldCheck className="text-primary" />
            {[' ', t('vault.separatePasswordExcludedFromSharesAndDeviceSync'), ' ']}</>
        )}
        empty={(
          <EmptyState
            icon={mode === 'trash' ? ArrowCounterClockwise : FolderOpen}
            title={mode === 'trash'
              ? t('vault.vaultTrashIsEmpty')
              : search
                ? t('vault.noMatchingResults')
                : current.id ? t('vault.thisVaultFolderIsEmpty') : t('vault.theVaultIsEmpty')}
            description={mode === 'trash'
              ? t('vault.filesMovedToTrashFromTheVaultAppearHere')
              : search
                ? t('vault.tryAnotherKeywordOrGoUpToContinueBrowsing')
                : t('vault.uploadFilesOrCreateAFolderItemsHereDoNotAppearInOtherWorkspace')}
            action={mode === 'files' && !search && (
              <Button
                size="sm"
                onClick={() => uploader.openPicker()}
                {...uploadDrop}
              >
                <UploadSimple data-icon="inline-start" />
                {[' ', t('vault.chooseFile'), ' ']}</Button>
            )}
          />
        )}
      />

      <Modal
        open={newFolderOpen}
        title={t('vault.newPrivateFolder')}
        description={t('vault.thisFolderExistsOnlyInsideTheVault')}
        onClose={() => setNewFolderOpen(false)}
        footer={(
          <>
            <Button variant="ghost" onClick={() => setNewFolderOpen(false)}>{t('vault.cancel')}</Button>
            <Button onClick={() => void createFolder()} disabled={busy || !newFolderName.trim()}>
              {[' ', t('vault.create'), ' ']}</Button>
          </>
        )}
      >
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="vault-folder-name">{t('vault.name')}</FieldLabel>
            <Input
              id="vault-folder-name"
              value={newFolderName}
              onChange={(event) => setNewFolderName(event.target.value)}
              placeholder={t('vault.forExampleIdScans')}
              autoFocus
              onKeyDown={(event) => event.key === 'Enter' && void createFolder()}
            />
          </Field>
        </FieldGroup>
      </Modal>

      <Modal
        open={Boolean(renameTarget)}
        title={t('vault.rename')}
        onClose={() => setRenameTarget(null)}
        footer={(
          <>
            <Button variant="ghost" onClick={() => setRenameTarget(null)}>{t('vault.cancel')}</Button>
            <Button onClick={() => void rename()} disabled={busy || !renameValue.trim()}>
              {[' ', t('vault.save'), ' ']}</Button>
          </>
        )}
      >
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="vault-rename-value">{t('vault.newName')}</FieldLabel>
            <Input
              id="vault-rename-value"
              value={renameValue}
              onChange={(event) => setRenameValue(event.target.value)}
              onKeyDown={(event) => event.key === 'Enter' && void rename()}
              autoFocus
            />
          </Field>
        </FieldGroup>
      </Modal>

      <AlertDialog
        open={Boolean(purgeTarget)}
        onOpenChange={(open) => !open && setPurgeTarget(null)}
      >
        <AlertDialogContent className="sm:max-w-md">
          <AlertDialogHeader>
            <AlertDialogTitle>{t('vault.deletePermanently')}</AlertDialogTitle>
            <AlertDialogDescription>
              {purgeTarget?.length === 1
                ? t('vault.willBePermanentlyDeletedFromTheVaultThisCannotBeUndone', [purgeTarget[0].name])
                : t('vault.itemsInVaultTrashWillBePermanentlyDeletedThisCannotBeUndone', [purgeTarget?.length ?? 0])}
              {[' ', t('vault.unreferencedImmutableObjectsReleaseQuotaAfterAGracePeriod'), ' ']}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{t('vault.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={busy}
              onClick={() => void confirmPurge()}
            >
              {[' ', t('vault.deletePermanently2'), ' ']}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </ViewShell>
  )
}

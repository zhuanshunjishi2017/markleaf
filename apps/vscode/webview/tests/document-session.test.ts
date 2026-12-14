import { expect, it, vi } from 'vitest'
import type * as vscode from 'vscode'
import { DocumentSession } from '../../src/document-session'

const stat = vi.hoisted(() => vi.fn())
vi.mock('vscode', () => {
  const subscribe = () => ({ dispose() {} })
  return {
    FilePermission: { Readonly: 1 },
    window: { onDidChangeWindowState: subscribe },
    workspace: {
      onDidChangeTextDocument: subscribe, onDidChangeConfiguration: subscribe, onWillSaveTextDocument: subscribe,
      getConfiguration: () => ({ get: () => ({}) }),
      fs: { stat, isWritableFileSystem: () => true },
    },
  }
})

it('checks write access again before applying edits and waits for a newer permission check', async () => {
  const doc = { uri: { scheme: 'file' }, version: 1 } as vscode.TextDocument
  const session = new DocumentSession(doc, () => {})
  const client = { permission: vi.fn(), changed: vi.fn(), saving: async () => true }
  session.attach(client)
  stat.mockResolvedValueOnce({})
  await session.refreshPermissions()
  expect(session.canWrite).toBe(true)
  let finish!: (value: { permissions: number }) => void
  const pending = new Promise<{ permissions: number }>(resolve => { finish = resolve })
  stat.mockResolvedValueOnce({}).mockReturnValueOnce(pending)
  const edit = session.apply(client, 1, { start: 0, end: 0, text: 'x' })
  const latest = session.refreshPermissions()
  await Promise.resolve()
  finish({ permissions: 1 })
  await latest
  await expect(edit).rejects.toThrow('只读')
  expect(client.permission).toHaveBeenLastCalledWith(false)
  stat.mockRejectedValueOnce({ code: 'NoPermissions' })
  await session.refreshPermissions()
  expect(session.canWrite).toBe(false)
  session.dispose()
})
